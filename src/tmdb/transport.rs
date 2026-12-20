//! Authentication, upstream failures and back-off.

use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::{StatusCode, header::HeaderMap};
use serde::Deserialize;
use suyori_contracts::buffa::MessageField;
use suyori_contracts::buffa_types::google::protobuf::Timestamp;
use suyori_contracts::suyori::plugin::v1::RateLimitBucket;
use tokio::sync::RwLock;

use super::{RATE_LIMIT_BUCKET_NAME, TmdbConfig, TmdbError};

/// Live HTTP rate-limit snapshot parsed from response headers when present.
#[derive(Debug, Clone)]
pub struct RateLimitSnapshot {
    /// Quota per window.
    pub limit: u32,
    /// Remaining requests in current window.
    pub remaining: u32,
    /// Optional window reset timestamp.
    pub reset_at: Option<Timestamp>,
    blocked: Option<StatusCode>,
}

impl RateLimitSnapshot {
    /// Convert to Suyori's Protobuf [`RateLimitBucket`].
    pub fn to_proto(&self) -> RateLimitBucket {
        RateLimitBucket {
            bucket_name: RATE_LIMIT_BUCKET_NAME.to_owned(),
            limit: self.limit,
            remaining: self.remaining,
            reset_at: self
                .reset_at
                .clone()
                .map(MessageField::some)
                .unwrap_or_else(MessageField::none),
            ..Default::default()
        }
    }
}

/// Shared execution context for outbound TMDB HTTP calls.
pub struct TmdbRequestContext<'a> {
    /// Reusable `reqwest` client.
    pub client: &'a reqwest::Client,
    /// Active TMDB plugin configuration.
    pub config: &'a TmdbConfig,
    /// Shared rate-limit snapshot updated from upstream headers.
    pub rate_limit: &'a RwLock<Option<RateLimitSnapshot>>,
}

pub(super) async fn get_json<T: for<'de> Deserialize<'de>>(
    ctx: &TmdbRequestContext<'_>,
    path: &str,
    query: &[(&str, &str)],
) -> Result<T, TmdbError> {
    if let Some(snapshot) = ctx.rate_limit.read().await.as_ref()
        && snapshot.active_deadline(SystemTime::now()).is_some()
    {
        return Err(snapshot.error());
    }
    ctx.config
        .require_api_key()
        .map_err(|_| TmdbError::Unauthorized("missing TMDB credential".into()))?;
    let base = ctx.config.api_base.trim_end_matches('/');
    let url = format!("{base}{path}");

    let mut req = ctx
        .client
        .get(&url)
        .header(reqwest::header::ACCEPT, "application/json");

    if !query.is_empty() {
        req = req.query(query);
    }

    if let Some(secret) = &ctx.config.api_key {
        let raw_secret = secret.expose();
        if ctx.config.auth_mode.uses_bearer(raw_secret) {
            req = req.bearer_auth(raw_secret);
        } else {
            req = req.query(&[("api_key", raw_secret)]);
        }
    }

    let response = req.send().await.map_err(|err| {
        // Strip URL from error so query-string API keys can never be logged.
        TmdbError::Upstream(format!("TMDB request failed: {}", err.without_url()))
    })?;

    let status = response.status();
    let now = SystemTime::now();
    let snapshot = parse_rate_limit_headers(response.headers(), status, now);
    {
        let mut guard = ctx.rate_limit.write().await;
        // A slower in-flight response must not cancel another request's cooldown.
        let current = guard.as_ref().and_then(|s| s.active_deadline(now));
        let next = snapshot.as_ref().and_then(|s| s.active_deadline(now));
        if current.is_none() || next > current {
            *guard = snapshot;
        }
    }
    match status.as_u16() {
        200..=299 => response.json::<T>().await.map_err(|err| {
            TmdbError::Upstream(format!("invalid TMDB JSON response: {}", err.without_url()))
        }),
        400 | 422 => Err(TmdbError::InvalidArgument(
            "TMDB rejected request parameters".into(),
        )),
        401 | 403 => Err(TmdbError::Unauthorized(format!(
            "TMDB API returned HTTP {}",
            status.as_u16()
        ))),
        404 | 410 => Err(TmdbError::NotFound(format!(
            "TMDB resource `{path}` not found"
        ))),
        429 => Err(TmdbError::RateLimited(
            "TMDB API returned HTTP 429 Too Many Requests".into(),
        )),
        code => Err(TmdbError::Upstream(format!(
            "TMDB API returned HTTP {code}"
        ))),
    }
}

impl RateLimitSnapshot {
    fn active_deadline(&self, now: SystemTime) -> Option<SystemTime> {
        self.blocked?;
        let reset = self.reset_at.as_ref()?;
        let end = UNIX_EPOCH.checked_add(std::time::Duration::new(
            reset.seconds.try_into().ok()?,
            reset.nanos.try_into().ok()?,
        ))?;
        (end > now).then_some(end)
    }

    fn error(&self) -> TmdbError {
        if self.blocked == Some(StatusCode::TOO_MANY_REQUESTS) {
            TmdbError::RateLimited("TMDB rate limit is still active".into())
        } else {
            TmdbError::Upstream("TMDB is temporarily unavailable".into())
        }
    }
}

fn parse_rate_limit_headers(
    headers: &HeaderMap,
    status: StatusCode,
    now: SystemTime,
) -> Option<RateLimitSnapshot> {
    let header = |name: &str| headers.get(name)?.to_str().ok().map(str::trim);
    let limit = header("x-ratelimit-limit").and_then(|v| v.parse().ok());
    let remaining = header("x-ratelimit-remaining").and_then(|v| v.parse().ok());
    let retry = header("retry-after").and_then(|s| {
        if s.bytes().all(|b| b.is_ascii_digit()) {
            now.checked_add(std::time::Duration::from_secs(s.parse().ok()?))
        } else {
            httpdate::parse_http_date(s).ok()
        }
    });
    let reset = retry.or_else(|| {
        let epoch = header("x-ratelimit-reset")?.parse().ok()?;
        UNIX_EPOCH.checked_add(std::time::Duration::from_secs(epoch))
    });
    let reset_at = reset.and_then(|time| {
        let since_epoch = time.duration_since(UNIX_EPOCH).ok()?;
        // Protobuf timestamps end in year 9999.
        (since_epoch.as_secs() <= 253_402_300_799).then(|| Timestamp {
            seconds: since_epoch.as_secs() as i64,
            nanos: since_epoch.subsec_nanos() as i32,
            ..Default::default()
        })
    });
    if limit.is_none() && remaining.is_none() && reset_at.is_none() {
        return None;
    }
    let blocked = match status {
        StatusCode::TOO_MANY_REQUESTS => Some(status),
        StatusCode::SERVICE_UNAVAILABLE if retry.is_some() => Some(status),
        _ if remaining == Some(0) && reset_at.is_some() => Some(StatusCode::TOO_MANY_REQUESTS),
        _ => None,
    };
    Some(RateLimitSnapshot {
        // The v1 integer fields have no presence bit. Never fabricate a capacity.
        limit: limit.unwrap_or_default(),
        remaining: if blocked.is_some() {
            0
        } else {
            remaining.unwrap_or_default()
        },
        reset_at,
        blocked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn retry_after_supports_both_syntaxes_without_quota_headers() {
        let now = UNIX_EPOCH + Duration::new(1_700_000_000, 321_000_000);
        for (value, deadline) in [
            ("30", now + Duration::from_secs(30)),
            (
                "Tue, 14 Nov 2023 22:13:50 GMT",
                UNIX_EPOCH + Duration::from_secs(1_700_000_030),
            ),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert("retry-after", value.parse().expect("valid header"));
            let status = parse_rate_limit_headers(&headers, StatusCode::TOO_MANY_REQUESTS, now)
                .expect("bucket");
            assert_eq!(status.limit, 0);
            assert_eq!(status.active_deadline(now), Some(deadline));
            assert_eq!(status.active_deadline(deadline), None);
        }
    }

    #[test]
    fn retry_after_wins_over_legacy_quota_and_preserves_error_category() {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-ratelimit-limit", "40"),
            ("x-ratelimit-remaining", "2"),
            ("x-ratelimit-reset", "10"),
            ("retry-after", "7"),
        ] {
            headers.insert(name, value.parse().expect("header"));
        }
        let status =
            parse_rate_limit_headers(&headers, StatusCode::SERVICE_UNAVAILABLE, UNIX_EPOCH)
                .expect("bucket");
        assert_eq!(status.limit, 40);
        assert_eq!(status.remaining, 0);
        assert_eq!(
            status.active_deadline(UNIX_EPOCH),
            Some(UNIX_EPOCH + Duration::from_secs(7))
        );
        assert!(matches!(status.error(), TmdbError::Upstream(_)));
    }

    #[test]
    fn invalid_delays_do_not_disable_requests() {
        for value in ["-2", "invalid", "18446744073709551615", "253402300800"] {
            let mut headers = HeaderMap::new();
            headers.insert("retry-after", value.parse().expect("valid header"));
            assert!(
                parse_rate_limit_headers(&headers, StatusCode::TOO_MANY_REQUESTS, UNIX_EPOCH)
                    .is_none()
            );
        }
    }
}
