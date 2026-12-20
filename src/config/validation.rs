//! Declarative configuration and safe base URL validation.

use suyori_contracts::buffa_types::google::protobuf::{Struct, value::Kind};
use suyori_plugin_sdk::ConfigValidation;
use url::Url;

use super::{ENV_TMDB_API_BASE, ENV_TMDB_IMAGE_BASE, TmdbAuthMode, TmdbConfig, TmdbConfigError};

/// Validate declarative configuration passed via `PluginService::ValidateConfig`.
pub fn validate_declarative_config(
    active: &TmdbConfig,
    override_cfg: Option<&Struct>,
) -> ConfigValidation {
    let mut validation = ConfigValidation::ok();

    if let Err(err) = active.validate() {
        validation = validation.with_error(err.to_string());
    }

    if let Err(err) = active.require_api_key() {
        validation = validation.with_error(err.to_string());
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

pub(super) fn validate_http_url(raw: &str, field: &'static str) -> Result<Url, TmdbConfigError> {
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
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(TmdbConfigError::InvalidUrl {
            field,
            reason: "base URLs must omit credentials, query strings and fragments".into(),
        });
    }
    if parsed.host_str().is_none() {
        return Err(TmdbConfigError::InvalidUrl {
            field,
            reason: "URL must contain a host".into(),
        });
    }
    Ok(parsed)
}
