//! Configuration loading and validation for `suyori-plugin-metadata-tmdb`.

use std::env;
use std::time::Duration;

use suyori_contracts::buffa_types::google::protobuf::{Struct, value::Kind};
use suyori_plugin_sdk::{ConfigValidation, SecretString, read_secret_file};
use thiserror::Error;
use url::Url;

/// Default TMDB REST API v3 base URL.
pub const DEFAULT_TMDB_API_BASE: &str = "https://api.themoviedb.org/3";
/// Default TMDB image CDN base URL.
pub const DEFAULT_TMDB_IMAGE_BASE: &str = "https://image.tmdb.org/t/p/original";
/// Default language sent to TMDB endpoints.
pub const DEFAULT_TMDB_LANGUAGE: &str = "en-US";
/// Default outbound HTTP timeout in milliseconds.
pub const DEFAULT_TIMEOUT_MS: u64 = 10_000;

/// Environment variable overriding the TMDB REST API base URL.
pub const ENV_TMDB_API_BASE: &str = "TMDB_API_BASE";
/// Environment variable overriding the TMDB image CDN base URL.
pub const ENV_TMDB_IMAGE_BASE: &str = "TMDB_IMAGE_BASE";
/// Environment variable pointing to a `file://` secret containing the TMDB API key or Bearer token.
pub const ENV_TMDB_API_KEY_FILE: &str = "TMDB_API_KEY_FILE";
/// Environment variable overriding the TMDB authentication mode (`auto`, `bearer`, `api_key`).
pub const ENV_TMDB_AUTH_MODE: &str = "TMDB_AUTH_MODE";
/// Environment variable overriding the default TMDB response language (e.g. `en-US`).
pub const ENV_TMDB_LANGUAGE: &str = "TMDB_LANGUAGE";
/// Environment variable overriding the outbound HTTP timeout in milliseconds.
pub const ENV_TMDB_TIMEOUT_MS: &str = "TMDB_TIMEOUT_MS";

/// Authentication transport mode for TMDB API credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TmdbAuthMode {
    /// Automatically choose Bearer token for JWT-like v4 Read Access Tokens and `api_key` query
    /// parameter for short v3 API keys.
    #[default]
    Auto,
    /// Send the secret in an `Authorization: Bearer <token>` header.
    Bearer,
    /// Send the secret in the `api_key` query parameter.
    ApiKey,
}

impl TmdbAuthMode {
    /// Parse an auth mode string (`auto`, `bearer`, `api_key`).
    pub fn parse(raw: &str) -> Result<Self, TmdbConfigError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "bearer" => Ok(Self::Bearer),
            "api_key" | "apikey" => Ok(Self::ApiKey),
            other => Err(TmdbConfigError::InvalidValue {
                field: ENV_TMDB_AUTH_MODE,
                reason: format!("expected `auto`, `bearer`, or `api_key`, got `{other}`"),
            }),
        }
    }

    /// Resolve whether a given secret value should be transmitted as a Bearer token.
    pub fn uses_bearer(self, secret: &str) -> bool {
        match self {
            Self::Bearer => true,
            Self::ApiKey => false,
            Self::Auto => {
                let trimmed = secret.trim();
                trimmed.len() > 48 || trimmed.split('.').count() == 3
            }
        }
    }
}

/// Errors raised while loading or validating [`TmdbConfig`].
#[derive(Debug, Error)]
pub enum TmdbConfigError {
    /// Configured URL is invalid or uses an unsupported scheme.
    #[error("invalid URL for `{field}`: {reason}")]
    InvalidUrl {
        /// Field name.
        field: &'static str,
        /// Safe diagnostic description.
        reason: String,
    },

    /// Failed to read a secret file via `suyori_plugin_sdk::read_secret_file`.
    #[error("secret load failure for `{field}`: {source}")]
    SecretRead {
        /// Field name.
        field: &'static str,
        /// Underlying SDK error (redacted).
        #[source]
        source: suyori_plugin_sdk::SdkError,
    },

    /// Environment variable value failed parsing or validation.
    #[error("invalid value for `{field}`: {reason}")]
    InvalidValue {
        /// Field name.
        field: &'static str,
        /// Safe diagnostic description.
        reason: String,
    },
}

/// Runtime configuration for `suyori-plugin-metadata-tmdb`.
#[derive(Debug, Clone)]
pub struct TmdbConfig {
    /// TMDB REST API v3 base URL (without trailing slash).
    pub api_base: String,
    /// TMDB image CDN base URL (without trailing slash).
    pub image_base: String,
    /// TMDB v4 Bearer token or v3 API key loaded strictly from a `file://` secret file.
    pub api_key: Option<SecretString>,
    /// Authentication transport mode (`auto`, `bearer`, `api_key`).
    pub auth_mode: TmdbAuthMode,
    /// Default BCP-47 language tag sent to TMDB endpoints.
    pub default_language: String,
    /// Outbound HTTP request timeout.
    pub request_timeout: Duration,
}

impl Default for TmdbConfig {
    fn default() -> Self {
        Self {
            api_base: DEFAULT_TMDB_API_BASE.to_owned(),
            image_base: DEFAULT_TMDB_IMAGE_BASE.to_owned(),
            api_key: None,
            auth_mode: TmdbAuthMode::Auto,
            default_language: DEFAULT_TMDB_LANGUAGE.to_owned(),
            request_timeout: Duration::from_millis(DEFAULT_TIMEOUT_MS),
        }
    }
}

impl TmdbConfig {
    /// Override the TMDB API base URL (useful for local tests or proxies).
    pub fn with_api_base(mut self, base: impl Into<String>) -> Self {
        self.api_base = base.into().trim_end_matches('/').to_owned();
        self
    }

    /// Override the TMDB image CDN base URL.
    pub fn with_image_base(mut self, base: impl Into<String>) -> Self {
        self.image_base = base.into().trim_end_matches('/').to_owned();
        self
    }

    /// Load a TMDB API key or Bearer token from a `file://` URI or local path.
    pub fn with_api_key_file(mut self, uri_or_path: &str) -> Result<Self, TmdbConfigError> {
        let key = read_secret_file(uri_or_path).map_err(|source| TmdbConfigError::SecretRead {
            field: ENV_TMDB_API_KEY_FILE,
            source,
        })?;
        self.api_key = Some(key);
        Ok(self)
    }

    /// Override the authentication mode (`Auto`, `Bearer`, or `ApiKey`).
    pub fn with_auth_mode(mut self, mode: TmdbAuthMode) -> Self {
        self.auth_mode = mode;
        self
    }

    /// Override the default language sent to TMDB endpoints.
    pub fn with_default_language(mut self, language: impl Into<String>) -> Self {
        self.default_language = language.into();
        self
    }

    /// Override the outbound HTTP timeout.
    pub fn with_request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// Load configuration from environment variables and `file://` secret paths.
    pub fn from_env() -> Result<Self, TmdbConfigError> {
        let mut cfg = Self::default();

        if let Some(base) = non_empty_env(ENV_TMDB_API_BASE) {
            cfg.api_base = base.trim_end_matches('/').to_owned();
        }
        if let Some(image_base) = non_empty_env(ENV_TMDB_IMAGE_BASE) {
            cfg.image_base = image_base.trim_end_matches('/').to_owned();
        }
        if let Some(key_file) = non_empty_env(ENV_TMDB_API_KEY_FILE) {
            cfg = cfg.with_api_key_file(&key_file)?;
        }
        if let Some(raw_mode) = non_empty_env(ENV_TMDB_AUTH_MODE) {
            cfg.auth_mode = TmdbAuthMode::parse(&raw_mode)?;
        }
        if let Some(lang) = non_empty_env(ENV_TMDB_LANGUAGE) {
            cfg.default_language = lang;
        }
        if let Some(raw_timeout) = non_empty_env(ENV_TMDB_TIMEOUT_MS) {
            let ms: u64 = raw_timeout
                .parse()
                .map_err(|err| TmdbConfigError::InvalidValue {
                    field: ENV_TMDB_TIMEOUT_MS,
                    reason: format!("{err}"),
                })?;
            if ms == 0 {
                return Err(TmdbConfigError::InvalidValue {
                    field: ENV_TMDB_TIMEOUT_MS,
                    reason: "must be greater than zero".into(),
                });
            }
            cfg.request_timeout = Duration::from_millis(ms);
        }

        cfg.validate()?;
        Ok(cfg)
    }

    /// Validate that configured URLs use HTTP/HTTPS and include hosts.
    pub fn validate(&self) -> Result<(), TmdbConfigError> {
        validate_http_url(&self.api_base, ENV_TMDB_API_BASE)?;
        validate_http_url(&self.image_base, ENV_TMDB_IMAGE_BASE)?;
        if self.default_language.trim().is_empty() {
            return Err(TmdbConfigError::InvalidValue {
                field: ENV_TMDB_LANGUAGE,
                reason: "language must not be empty".into(),
            });
        }
        Ok(())
    }

    /// Extract egress host hints for `PluginManifest.egress_hosts_hint`.
    pub fn egress_hosts_hint(&self) -> Vec<String> {
        let mut hosts = Vec::new();
        for raw in [&self.api_base, &self.image_base] {
            if let Ok(parsed) = Url::parse(raw)
                && let Some(host) = parsed.host_str()
            {
                let entry = match parsed.port() {
                    Some(port) => format!("{host}:{port}"),
                    None => host.to_owned(),
                };
                if !hosts.contains(&entry) {
                    hosts.push(entry);
                }
            }
        }
        hosts
    }
}

/// Validate declarative configuration passed via `PluginService::ValidateConfig`.
pub fn validate_declarative_config(
    active: &TmdbConfig,
    override_cfg: Option<&Struct>,
) -> ConfigValidation {
    let mut validation = ConfigValidation::ok();

    if let Err(err) = active.validate() {
        validation = validation.with_error(err.to_string());
    }

    if active.api_key.is_none() {
        validation = validation.with_warning(
            "TMDB_API_KEY_FILE is not configured; live api.themoviedb.org requests require credentials",
        );
    }

    let Some(cfg) = override_cfg else {
        return validation;
    };

    if let Some(val) = cfg.fields.get("api_base") {
        match &val.kind {
            Some(Kind::StringValue(raw)) => {
                if let Err(err) = validate_http_url(raw, ENV_TMDB_API_BASE) {
                    validation = validation.with_error(err.to_string());
                }
            }
            _ => {
                validation = validation.with_error("api_base must be a string");
            }
        }
    }

    if let Some(val) = cfg.fields.get("image_base") {
        match &val.kind {
            Some(Kind::StringValue(raw)) => {
                if let Err(err) = validate_http_url(raw, ENV_TMDB_IMAGE_BASE) {
                    validation = validation.with_error(err.to_string());
                }
            }
            _ => {
                validation = validation.with_error("image_base must be a string");
            }
        }
    }

    if let Some(val) = cfg.fields.get("auth_mode") {
        match &val.kind {
            Some(Kind::StringValue(raw)) => {
                if let Err(err) = TmdbAuthMode::parse(raw) {
                    validation = validation.with_error(err.to_string());
                }
            }
            _ => {
                validation = validation.with_error("auth_mode must be a string");
            }
        }
    }

    if let Some(val) = cfg.fields.get("timeout_ms") {
        match &val.kind {
            Some(Kind::NumberValue(ms)) if ms.is_finite() && *ms > 0.0 => {}
            _ => {
                validation = validation.with_error("timeout_ms must be a positive number");
            }
        }
    }

    validation
}

fn validate_http_url(raw: &str, field: &'static str) -> Result<Url, TmdbConfigError> {
    let parsed = Url::parse(raw).map_err(|err| TmdbConfigError::InvalidUrl {
        field,
        reason: err.to_string(),
    })?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => {
            return Err(TmdbConfigError::InvalidUrl {
                field,
                reason: format!("unsupported scheme `{other}`"),
            });
        }
    }
    if parsed.host_str().is_none() {
        return Err(TmdbConfigError::InvalidUrl {
            field,
            reason: "URL must contain a host".into(),
        });
    }
    Ok(parsed)
}

fn non_empty_env(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_mode_auto_detects_bearer_and_api_key() {
        assert!(!TmdbAuthMode::Auto.uses_bearer("short-v3-key"));
        assert!(TmdbAuthMode::Auto.uses_bearer("a.b.c"));
        assert!(
            TmdbAuthMode::Auto
                .uses_bearer("this-is-a-long-read-access-token-exceeding-48-characters")
        );
        assert!(TmdbAuthMode::Bearer.uses_bearer("short"));
        assert!(!TmdbAuthMode::ApiKey.uses_bearer("a.b.c"));
    }

    #[test]
    fn debug_redacts_api_key_secret() {
        let cfg = TmdbConfig {
            api_key: Some(SecretString::new("super-sensitive-tmdb-credential")),
            ..Default::default()
        };
        let debug_str = format!("{cfg:?}");
        assert!(!debug_str.contains("super-sensitive-tmdb-credential"));
        assert!(debug_str.contains("REDACTED"));
    }

    #[test]
    fn rejects_invalid_scheme_url() {
        let cfg = TmdbConfig::default().with_api_base("ftp://example.invalid/3");
        assert!(cfg.validate().is_err());
    }
}
