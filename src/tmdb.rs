//! TMDB metadata lookup and domain checks.

mod discover;
mod domain;
mod fields;
mod media;
mod transport;
mod wire;

use suyori_contracts::suyori::common::v1::{ExternalId, MediaDomain};
use suyori_contracts::suyori::plugin::v1::{EpisodeMetadata, MediaMetadata};
use thiserror::Error;

use crate::config::TmdbConfig;
use crate::service::PLUGIN_ID;
pub(crate) use discover::recommendations;
pub use discover::{fetch_catalog, search_media};
use domain::check_details;
use fields::{effective_language, normalize_language_tag};
pub use fields::{map_movie_status, map_tv_status};
use media::{map_episode_node, map_movie_details, map_tv_details};
use transport::get_json;
pub use transport::{RateLimitSnapshot, TmdbRequestContext};
use wire::{TmdbFindResponse, TmdbMovieDetails, TmdbSeasonDetails, TmdbTvDetails};

/// TMDB external ID provider identifier.
pub const TMDB_PROVIDER: &str = "tmdb";
/// IMDb external ID provider identifier.
pub const IMDB_PROVIDER: &str = "imdb";
/// TVDB external ID provider identifier.
pub const TVDB_PROVIDER: &str = "tvdb";
/// Rate-limit bucket identifier reported via `GetRateLimitStatus`.
pub const RATE_LIMIT_BUCKET_NAME: &str = "tmdb_api";
/// Maximum batch size advertised by `GetMetadataCapabilities`.
pub const MAX_BATCH_SIZE: u32 = 20;

/// TMDB enforces a maximum page of 500, even when the reported page count is larger.
pub const MAX_PAGE: u32 = 500;

/// Paginated TMDB response metadata.
#[derive(Debug, Clone, Default)]
pub struct PageMeta {
    /// Next page token (empty when no more pages exist).
    pub next_page_token: String,
    /// Optional total item count reported by TMDB.
    pub total_size: Option<u64>,
}

/// Errors raised while querying the TMDB REST API.
#[derive(Debug, Error)]
pub enum TmdbError {
    /// Caller supplied invalid arguments.
    #[error("invalid TMDB metadata request: {0}")]
    InvalidArgument(String),

    /// Requested media, season, or catalog was not found.
    #[error("TMDB resource not found: {0}")]
    NotFound(String),

    /// TMDB rejected authentication credentials (HTTP 401/403).
    #[error("TMDB authentication failed: {0}")]
    Unauthorized(String),

    /// TMDB rate limit exceeded (HTTP 429).
    #[error("TMDB rate limit exceeded: {0}")]
    RateLimited(String),

    /// Upstream HTTP transport or JSON decoding failure.
    #[error("TMDB upstream error: {0}")]
    Upstream(String),
}

/// Probe TMDB reachability and authentication via `GET /configuration`.
pub async fn health_ping(ctx: &TmdbRequestContext<'_>) -> Result<(), TmdbError> {
    let body: serde_json::Value = get_json(ctx, "/configuration", &[]).await?;
    if !body
        .pointer("/images/secure_base_url")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|v| v.starts_with("https://"))
    {
        return Err(TmdbError::Upstream(
            "invalid TMDB configuration response".into(),
        ));
    }
    Ok(())
}

/// Fetch full movie or TV show metadata from TMDB for a non-anime domain.
pub async fn fetch_media_metadata(
    ctx: &TmdbRequestContext<'_>,
    domain: MediaDomain,
    external_id: &ExternalId,
    preferred_languages: &[String],
) -> Result<MediaMetadata, TmdbError> {
    let tmdb_id = resolve_tmdb_id(ctx, domain, external_id).await?;
    let lang = effective_language(ctx.config, preferred_languages);
    let primary_lang_tag = normalize_language_tag(&lang);

    match domain {
        MediaDomain::MEDIA_DOMAIN_MOVIE => {
            let path = format!("/movie/{tmdb_id}");
            let details: TmdbMovieDetails = get_json(
                ctx,
                &path,
                &[
                    ("append_to_response", "external_ids,translations,keywords"),
                    ("language", &lang),
                ],
            )
            .await?;
            check_details(
                tmdb_id,
                details.id,
                details.original_language.as_deref(),
                &details.origin_country,
                &details.genres,
                details
                    .keywords
                    .as_ref()
                    .map(|k| k.keywords.as_slice())
                    .unwrap_or_default(),
            )?;
            Ok(map_movie_details(
                &details,
                &ctx.config.image_base,
                &primary_lang_tag,
            ))
        }
        MediaDomain::MEDIA_DOMAIN_SHOW => {
            let details = checked_series(ctx, tmdb_id, &lang).await?;
            Ok(map_tv_details(
                &details,
                &ctx.config.image_base,
                &primary_lang_tag,
            ))
        }
        MediaDomain::MEDIA_DOMAIN_ANIME | MediaDomain::MEDIA_DOMAIN_UNSPECIFIED => {
            Err(TmdbError::InvalidArgument(
                "metadata_tmdb only supports MEDIA_DOMAIN_SHOW and MEDIA_DOMAIN_MOVIE".into(),
            ))
        }
    }
}

async fn checked_series(
    ctx: &TmdbRequestContext<'_>,
    id: u64,
    lang: &str,
) -> Result<TmdbTvDetails, TmdbError> {
    let details: TmdbTvDetails = get_json(
        ctx,
        &format!("/tv/{id}"),
        &[
            ("append_to_response", "external_ids,translations,keywords"),
            ("language", lang),
        ],
    )
    .await?;
    check_details(
        id,
        details.id,
        details.original_language.as_deref(),
        &details.origin_country,
        &details.genres,
        details
            .keywords
            .as_ref()
            .map(|k| k.results.as_slice())
            .unwrap_or_default(),
    )?;
    Ok(details)
}

/// Fetch episode metadata for a non-anime TV show, optionally scoped to a single season.
pub async fn fetch_episodes_metadata(
    ctx: &TmdbRequestContext<'_>,
    external_id: &ExternalId,
    season_number: Option<u32>,
    preferred_languages: &[String],
) -> Result<Vec<EpisodeMetadata>, TmdbError> {
    let tmdb_id = resolve_tmdb_id(ctx, MediaDomain::MEDIA_DOMAIN_SHOW, external_id).await?;
    let lang = effective_language(ctx.config, preferred_languages);
    let primary_lang_tag = normalize_language_tag(&lang);

    // A season endpoint alone cannot identify anime or a mismatched series.
    let details = checked_series(ctx, tmdb_id, &lang).await?;
    let season_numbers: Vec<u32> = match season_number {
        Some(season) => vec![season],
        None => details
            .seasons
            .into_iter()
            .map(|s| s.season_number)
            .collect(),
    };

    let mut episodes = Vec::new();
    for season_num in season_numbers {
        let path = format!("/tv/{tmdb_id}/season/{season_num}");
        let season: TmdbSeasonDetails = match get_json(ctx, &path, &[("language", &lang)]).await {
            Ok(data) => data,
            Err(TmdbError::NotFound(_)) if season_number.is_none() => continue,
            Err(err) => return Err(err),
        };
        if season.season_number != season_num
            || season.episodes.iter().any(|e| {
                e.season_number.is_some_and(|n| n != season_num)
                    || e.show_id.is_some_and(|id| id != tmdb_id)
            })
        {
            return Err(TmdbError::Upstream(
                "TMDB returned a different series or season".into(),
            ));
        }
        let fallback_season = season_num;
        for ep in season.episodes {
            episodes.push(map_episode_node(
                &ep,
                fallback_season,
                &ctx.config.image_base,
                &primary_lang_tag,
            ));
        }
    }

    Ok(episodes)
}

async fn resolve_tmdb_id(
    ctx: &TmdbRequestContext<'_>,
    domain: MediaDomain,
    external_id: &ExternalId,
) -> Result<u64, TmdbError> {
    if external_id.domain != suyori_contracts::buffa::EnumValue::from(domain)
        || !matches!(
            domain,
            MediaDomain::MEDIA_DOMAIN_SHOW | MediaDomain::MEDIA_DOMAIN_MOVIE
        )
    {
        return Err(TmdbError::InvalidArgument(
            "external ID domain must match the requested Show or Movie".into(),
        ));
    }
    let raw_val = external_id.value.trim();
    let digits = |value: &str| !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
    match external_id.provider.trim().to_ascii_lowercase().as_str() {
        "" | TMDB_PROVIDER if digits(raw_val) => raw_val
            .parse::<u64>()
            .ok()
            .filter(|i| *i > 0)
            .ok_or_else(|| TmdbError::InvalidArgument("invalid TMDB ID".into())),
        IMDB_PROVIDER if raw_val.strip_prefix("tt").is_some_and(digits) => {
            find_by_external_source(ctx, domain, raw_val, "imdb_id").await
        }
        TVDB_PROVIDER if digits(raw_val) => {
            find_by_external_source(ctx, domain, raw_val, "tvdb_id").await
        }
        _ => Err(TmdbError::InvalidArgument(
            "invalid TMDB, IMDb or TVDB external ID".into(),
        )),
    }
}

async fn find_by_external_source(
    ctx: &TmdbRequestContext<'_>,
    domain: MediaDomain,
    external_value: &str,
    external_source: &str,
) -> Result<u64, TmdbError> {
    let path = format!("/find/{external_value}");
    let resp: TmdbFindResponse =
        get_json(ctx, &path, &[("external_source", external_source)]).await?;

    let found = match domain {
        MediaDomain::MEDIA_DOMAIN_MOVIE => resp.movie_results.first().map(|r| r.id),
        MediaDomain::MEDIA_DOMAIN_SHOW => resp.tv_results.first().map(|r| r.id),
        _ => None,
    };

    found.filter(|id| *id > 0).ok_or_else(|| {
        TmdbError::NotFound(format!(
            "no TMDB match found for `{external_value}` ({external_source})"
        ))
    })
}
