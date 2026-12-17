//! TMDB REST API v3 client and mappers for non-anime Shows and Movies.

use std::collections::{BTreeSet, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use suyori_contracts::buffa::{EnumValue, MessageField};
use suyori_contracts::buffa_types::google::protobuf::Timestamp;
use suyori_contracts::suyori::common::v1::{
    AnimeFormat, Artwork, EpisodeKind, EpisodeRef, ExternalId, LocalizedText, MediaDomain,
    ReleaseStatus,
};
use suyori_contracts::suyori::plugin::v1::{
    CatalogEntry, EpisodeMetadata, MediaMetadata, RateLimitBucket,
};
use thiserror::Error;
use time::{Date, Month};
use tokio::sync::RwLock;

use crate::config::TmdbConfig;
use crate::service::{
    CATALOG_POPULAR_MOVIES, CATALOG_POPULAR_SHOWS, CATALOG_TRENDING_MOVIES, CATALOG_TRENDING_SHOWS,
    PLUGIN_ID,
};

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

/// Live HTTP rate-limit snapshot parsed from response headers when present.
#[derive(Debug, Clone)]
pub struct RateLimitSnapshot {
    /// Quota per window.
    pub limit: u32,
    /// Remaining requests in current window.
    pub remaining: u32,
    /// Optional window reset timestamp.
    pub reset_at: Option<Timestamp>,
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

/// Shared execution context for outbound TMDB HTTP calls.
pub struct TmdbRequestContext<'a> {
    /// Reusable `reqwest` client.
    pub client: &'a reqwest::Client,
    /// Active TMDB plugin configuration.
    pub config: &'a TmdbConfig,
    /// Shared rate-limit snapshot updated from upstream headers.
    pub rate_limit: &'a RwLock<Option<RateLimitSnapshot>>,
}

#[derive(Debug, Deserialize)]
struct TmdbNamedItem {
    name: String,
}

#[derive(Debug, Deserialize)]
struct TmdbExternalIds {
    #[serde(default)]
    imdb_id: Option<String>,
    #[serde(default)]
    tvdb_id: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TmdbTranslationsEnvelope {
    #[serde(default)]
    translations: Vec<TmdbTranslationEntry>,
}

#[derive(Debug, Deserialize)]
struct TmdbTranslationEntry {
    #[serde(default)]
    iso_639_1: Option<String>,
    #[serde(default)]
    iso_3166_1: Option<String>,
    #[serde(default)]
    data: Option<TmdbTranslationData>,
}

#[derive(Debug, Deserialize)]
struct TmdbTranslationData {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    overview: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TmdbMovieKeywords {
    #[serde(default)]
    keywords: Vec<TmdbNamedItem>,
}

#[derive(Debug, Deserialize)]
struct TmdbTvKeywords {
    #[serde(default)]
    results: Vec<TmdbNamedItem>,
}

#[derive(Debug, Deserialize)]
struct TmdbMovieDetails {
    id: u64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    original_title: Option<String>,
    #[serde(default)]
    original_language: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    runtime: Option<u32>,
    #[serde(default)]
    vote_average: Option<f32>,
    #[serde(default)]
    adult: Option<bool>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
    #[serde(default)]
    imdb_id: Option<String>,
    #[serde(default)]
    genres: Vec<TmdbNamedItem>,
    #[serde(default)]
    production_companies: Vec<TmdbNamedItem>,
    #[serde(default)]
    external_ids: Option<TmdbExternalIds>,
    #[serde(default)]
    translations: Option<TmdbTranslationsEnvelope>,
    #[serde(default)]
    keywords: Option<TmdbMovieKeywords>,
}

#[derive(Debug, Deserialize)]
struct TmdbSeasonSummary {
    season_number: u32,
}

#[derive(Debug, Deserialize)]
struct TmdbEpisodeSummary {
    #[serde(default)]
    runtime: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct TmdbTvDetails {
    id: u64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    original_name: Option<String>,
    #[serde(default)]
    original_language: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    first_air_date: Option<String>,
    #[serde(default)]
    last_air_date: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    number_of_episodes: Option<u32>,
    #[serde(default)]
    episode_run_time: Vec<u32>,
    #[serde(default)]
    last_episode_to_air: Option<TmdbEpisodeSummary>,
    #[serde(default)]
    vote_average: Option<f32>,
    #[serde(default)]
    adult: Option<bool>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
    #[serde(default)]
    genres: Vec<TmdbNamedItem>,
    #[serde(default)]
    networks: Vec<TmdbNamedItem>,
    #[serde(default)]
    production_companies: Vec<TmdbNamedItem>,
    #[serde(default)]
    seasons: Vec<TmdbSeasonSummary>,
    #[serde(default)]
    external_ids: Option<TmdbExternalIds>,
    #[serde(default)]
    translations: Option<TmdbTranslationsEnvelope>,
    #[serde(default)]
    keywords: Option<TmdbTvKeywords>,
}

#[derive(Debug, Deserialize)]
struct TmdbSeasonDetails {
    #[serde(default)]
    season_number: u32,
    #[serde(default)]
    episodes: Vec<TmdbEpisodeNode>,
}

#[derive(Debug, Deserialize)]
struct TmdbEpisodeNode {
    id: u64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    air_date: Option<String>,
    #[serde(default)]
    episode_number: u32,
    #[serde(default)]
    season_number: Option<u32>,
    #[serde(default)]
    runtime: Option<u32>,
    #[serde(default)]
    still_path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TmdbFindResponse {
    #[serde(default)]
    movie_results: Vec<TmdbIdOnly>,
    #[serde(default)]
    tv_results: Vec<TmdbIdOnly>,
}

#[derive(Debug, Deserialize)]
struct TmdbIdOnly {
    id: u64,
}

#[derive(Debug, Deserialize)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
struct TmdbPagedResponse<T> {
    #[serde(default)]
    page: Option<u32>,
    #[serde(default)]
    total_pages: Option<u32>,
    #[serde(default)]
    total_results: Option<u64>,
    #[serde(default = "Vec::new")]
    results: Vec<T>,
}

#[derive(Debug, Deserialize)]
struct TmdbSearchItem {
    id: u64,
    #[serde(default)]
    media_type: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    original_title: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    original_name: Option<String>,
    #[serde(default)]
    original_language: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    first_air_date: Option<String>,
    #[serde(default)]
    vote_average: Option<f32>,
    #[serde(default)]
    adult: Option<bool>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TmdbCatalogItem {
    id: u64,
    #[serde(default)]
    vote_average: Option<f32>,
}

/// Probe TMDB reachability and authentication via `GET /configuration`.
pub async fn health_ping(ctx: &TmdbRequestContext<'_>) -> Result<(), TmdbError> {
    let _body: serde_json::Value = get_json(ctx, "/configuration", &[]).await?;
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
            Ok(map_movie_details(
                &details,
                &ctx.config.image_base,
                &primary_lang_tag,
            ))
        }
        MediaDomain::MEDIA_DOMAIN_SHOW => {
            let path = format!("/tv/{tmdb_id}");
            let details: TmdbTvDetails = get_json(
                ctx,
                &path,
                &[
                    ("append_to_response", "external_ids,translations,keywords"),
                    ("language", &lang),
                ],
            )
            .await?;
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

    let season_numbers: Vec<u32> = match season_number {
        Some(season) => vec![season],
        None => {
            let path = format!("/tv/{tmdb_id}");
            let details: TmdbTvDetails = get_json(ctx, &path, &[("language", &lang)]).await?;
            details
                .seasons
                .into_iter()
                .map(|s| s.season_number)
                .collect()
        }
    };

    let mut episodes = Vec::new();
    for season_num in season_numbers {
        let path = format!("/tv/{tmdb_id}/season/{season_num}");
        let season: TmdbSeasonDetails = match get_json(ctx, &path, &[("language", &lang)]).await {
            Ok(data) => data,
            Err(TmdbError::NotFound(_)) if season_number.is_none() => continue,
            Err(err) => return Err(err),
        };
        let fallback_season = season.season_number;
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

/// Search TMDB movies and/or non-anime TV shows.
pub async fn search_media(
    ctx: &TmdbRequestContext<'_>,
    domain: MediaDomain,
    query_text: &str,
    release_year: Option<u32>,
    page_num: u32,
) -> Result<(Vec<MediaMetadata>, PageMeta), TmdbError> {
    let trimmed = query_text.trim();
    if trimmed.is_empty() {
        return Err(TmdbError::InvalidArgument(
            "search query must not be empty".into(),
        ));
    }

    let lang = ctx.config.default_language.as_str();
    let primary_lang_tag = normalize_language_tag(lang);
    let page_str = page_num.to_string();
    let year_str = release_year.map(|y| y.to_string());

    let (path, mut params) = match domain {
        MediaDomain::MEDIA_DOMAIN_MOVIE => {
            let mut p = vec![
                ("query", trimmed),
                ("page", page_str.as_str()),
                ("language", lang),
            ];
            if let Some(ref yr) = year_str {
                p.push(("year", yr.as_str()));
            }
            ("/search/movie", p)
        }
        MediaDomain::MEDIA_DOMAIN_SHOW => {
            let mut p = vec![
                ("query", trimmed),
                ("page", page_str.as_str()),
                ("language", lang),
            ];
            if let Some(ref yr) = year_str {
                p.push(("first_air_date_year", yr.as_str()));
            }
            ("/search/tv", p)
        }
        MediaDomain::MEDIA_DOMAIN_UNSPECIFIED => (
            "/search/multi",
            vec![
                ("query", trimmed),
                ("page", page_str.as_str()),
                ("language", lang),
            ],
        ),
        MediaDomain::MEDIA_DOMAIN_ANIME => {
            return Err(TmdbError::InvalidArgument(
                "metadata_tmdb strictly rejects MEDIA_DOMAIN_ANIME".into(),
            ));
        }
    };

    params.push(("include_adult", "false"));

    let response: TmdbPagedResponse<TmdbSearchItem> = get_json(ctx, path, &params).await?;
    let mut items = Vec::with_capacity(response.results.len());
    for item in &response.results {
        let resolved_domain = match domain {
            MediaDomain::MEDIA_DOMAIN_MOVIE => MediaDomain::MEDIA_DOMAIN_MOVIE,
            MediaDomain::MEDIA_DOMAIN_SHOW => MediaDomain::MEDIA_DOMAIN_SHOW,
            MediaDomain::MEDIA_DOMAIN_UNSPECIFIED => match item.media_type.as_deref() {
                Some("movie") => MediaDomain::MEDIA_DOMAIN_MOVIE,
                Some("tv") => MediaDomain::MEDIA_DOMAIN_SHOW,
                _ => continue,
            },
            MediaDomain::MEDIA_DOMAIN_ANIME => continue,
        };
        items.push(map_search_item(
            item,
            resolved_domain,
            &ctx.config.image_base,
            &primary_lang_tag,
        ));
    }

    let page_meta = build_page_meta(
        response.page.unwrap_or(page_num),
        response.total_pages,
        response.total_results,
    );
    Ok((items, page_meta))
}

/// Fetch one of the four TMDB discovery catalogs.
pub async fn fetch_catalog(
    ctx: &TmdbRequestContext<'_>,
    catalog_id: &str,
    filters: &HashMap<String, String>,
    page_num: u32,
) -> Result<(Vec<CatalogEntry>, PageMeta), TmdbError> {
    let lang = filters
        .get("language")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(ctx.config.default_language.as_str());
    let page_str = page_num.to_string();

    let time_window = match filters
        .get("time_window")
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("") | Some("week") => "week",
        Some("day") => "day",
        Some(other) => {
            return Err(TmdbError::InvalidArgument(format!(
                "invalid time_window `{other}`; expected `day` or `week`"
            )));
        }
    };

    let (path, domain, reason, extra_region) = match catalog_id {
        CATALOG_TRENDING_MOVIES => (
            format!("/trending/movie/{time_window}"),
            MediaDomain::MEDIA_DOMAIN_MOVIE,
            "Trending movie on TMDB",
            None,
        ),
        CATALOG_TRENDING_SHOWS => (
            format!("/trending/tv/{time_window}"),
            MediaDomain::MEDIA_DOMAIN_SHOW,
            "Trending show on TMDB",
            None,
        ),
        CATALOG_POPULAR_MOVIES => (
            "/movie/popular".to_owned(),
            MediaDomain::MEDIA_DOMAIN_MOVIE,
            "Popular movie on TMDB",
            filters
                .get("region")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty()),
        ),
        CATALOG_POPULAR_SHOWS => (
            "/tv/popular".to_owned(),
            MediaDomain::MEDIA_DOMAIN_SHOW,
            "Popular show on TMDB",
            None,
        ),
        other => {
            return Err(TmdbError::NotFound(format!(
                "unknown TMDB catalog `{other}`"
            )));
        }
    };

    let mut params = vec![("page", page_str.as_str()), ("language", lang)];
    if let Some(region) = extra_region {
        params.push(("region", region));
    }

    let response: TmdbPagedResponse<TmdbCatalogItem> = get_json(ctx, &path, &params).await?;
    let entries = response
        .results
        .into_iter()
        .map(|item| CatalogEntry {
            external_id: MessageField::some(ExternalId {
                provider: TMDB_PROVIDER.to_owned(),
                domain: EnumValue::from(domain),
                value: item.id.to_string(),
                confidence: 1.0,
                source_plugin_id: PLUGIN_ID.to_owned(),
                ..Default::default()
            }),
            score_hint: item.vote_average,
            reason: reason.to_owned(),
            ..Default::default()
        })
        .collect();

    let page_meta = build_page_meta(
        response.page.unwrap_or(page_num),
        response.total_pages,
        response.total_results,
    );
    Ok((entries, page_meta))
}

async fn resolve_tmdb_id(
    ctx: &TmdbRequestContext<'_>,
    domain: MediaDomain,
    external_id: &ExternalId,
) -> Result<u64, TmdbError> {
    let raw_val = external_id.value.trim();
    if raw_val.is_empty() {
        return Err(TmdbError::InvalidArgument(
            "external_id.value must not be empty".into(),
        ));
    }

    match external_id.provider.trim().to_ascii_lowercase().as_str() {
        "" | TMDB_PROVIDER => raw_val
            .parse::<u64>()
            .map_err(|_| TmdbError::InvalidArgument(format!("non-numeric tmdb id `{raw_val}`"))),
        IMDB_PROVIDER => find_by_external_source(ctx, domain, raw_val, "imdb_id").await,
        TVDB_PROVIDER => find_by_external_source(ctx, domain, raw_val, "tvdb_id").await,
        other => Err(TmdbError::InvalidArgument(format!(
            "unsupported id provider `{other}`; expected `tmdb`, `imdb`, or `tvdb`"
        ))),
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

    found.ok_or_else(|| {
        TmdbError::NotFound(format!(
            "no TMDB match found for `{external_value}` ({external_source})"
        ))
    })
}

async fn get_json<T: for<'de> Deserialize<'de>>(
    ctx: &TmdbRequestContext<'_>,
    path: &str,
    query: &[(&str, &str)],
) -> Result<T, TmdbError> {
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

    if let Some(snapshot) = parse_rate_limit_headers(response.headers()) {
        let mut guard = ctx.rate_limit.write().await;
        *guard = Some(snapshot);
    }

    let status = response.status();
    match status.as_u16() {
        200..=299 => response
            .json::<T>()
            .await
            .map_err(|err| TmdbError::Upstream(format!("invalid TMDB JSON response: {err}"))),
        401 | 403 => Err(TmdbError::Unauthorized(format!(
            "TMDB API returned HTTP {}",
            status.as_u16()
        ))),
        404 => Err(TmdbError::NotFound(format!(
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

fn map_movie_details(
    movie: &TmdbMovieDetails,
    image_base: &str,
    primary_lang: &str,
) -> MediaMetadata {
    let domain = MediaDomain::MEDIA_DOMAIN_MOVIE;
    let mut external_ids = vec![make_external_id(
        TMDB_PROVIDER,
        domain,
        movie.id.to_string(),
        1.0,
    )];

    let imdb_id = movie
        .external_ids
        .as_ref()
        .and_then(|e| e.imdb_id.as_deref())
        .or(movie.imdb_id.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(imdb) = imdb_id {
        external_ids.push(make_external_id(
            IMDB_PROVIDER,
            domain,
            imdb.to_owned(),
            0.95,
        ));
    }

    if let Some(tvdb_id) = movie.external_ids.as_ref().and_then(|e| e.tvdb_id) {
        external_ids.push(make_external_id(
            TVDB_PROVIDER,
            domain,
            tvdb_id.to_string(),
            0.9,
        ));
    }

    let mut titles = Vec::new();
    push_unique_localized(&mut titles, primary_lang, movie.title.as_deref());
    if let Some(orig_lang) = movie.original_language.as_deref() {
        push_unique_localized(&mut titles, orig_lang, movie.original_title.as_deref());
    }
    let mut synopses = Vec::new();
    push_unique_localized(&mut synopses, primary_lang, movie.overview.as_deref());

    if let Some(translations) = &movie.translations {
        for entry in &translations.translations {
            let lang =
                format_translation_lang(entry.iso_639_1.as_deref(), entry.iso_3166_1.as_deref());
            if let Some(data) = &entry.data {
                push_unique_localized(&mut titles, &lang, data.title.as_deref());
                push_unique_localized(&mut synopses, &lang, data.overview.as_deref());
            }
        }
    }

    let release_year = movie.release_date.as_deref().and_then(parse_year_prefix);
    let started_at = movie.release_date.as_deref().and_then(parse_iso_date);

    let genres = movie
        .genres
        .iter()
        .map(|g| g.name.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();

    let tags = movie
        .keywords
        .as_ref()
        .map(|kw| {
            kw.keywords
                .iter()
                .map(|k| k.name.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let studios = dedup_names(movie.production_companies.iter().map(|c| c.name.as_str()));

    let artwork = collect_artwork(
        image_base,
        movie.poster_path.as_deref(),
        movie.backdrop_path.as_deref(),
    );

    MediaMetadata {
        domain: EnumValue::from(domain),
        external_ids,
        anime_format: EnumValue::from(AnimeFormat::ANIME_FORMAT_UNSPECIFIED),
        release_status: EnumValue::from(map_movie_status(movie.status.as_deref())),
        titles,
        synopses,
        release_year,
        started_at: started_at
            .clone()
            .map(MessageField::some)
            .unwrap_or_else(MessageField::none),
        ended_at: started_at
            .map(MessageField::some)
            .unwrap_or_else(MessageField::none),
        total_episodes: None,
        runtime_seconds: movie.runtime.map(|m| m.saturating_mul(60)),
        genres,
        tags,
        studios,
        community_score: movie.vote_average,
        artwork,
        relations: Vec::new(),
        is_adult: movie.adult.unwrap_or(false),
        ..Default::default()
    }
}

fn map_tv_details(tv: &TmdbTvDetails, image_base: &str, primary_lang: &str) -> MediaMetadata {
    let domain = MediaDomain::MEDIA_DOMAIN_SHOW;
    let mut external_ids = vec![make_external_id(
        TMDB_PROVIDER,
        domain,
        tv.id.to_string(),
        1.0,
    )];

    if let Some(ext) = &tv.external_ids {
        if let Some(imdb) = ext
            .imdb_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            external_ids.push(make_external_id(
                IMDB_PROVIDER,
                domain,
                imdb.to_owned(),
                0.95,
            ));
        }
        if let Some(tvdb_id) = ext.tvdb_id {
            external_ids.push(make_external_id(
                TVDB_PROVIDER,
                domain,
                tvdb_id.to_string(),
                0.95,
            ));
        }
    }

    let mut titles = Vec::new();
    push_unique_localized(&mut titles, primary_lang, tv.name.as_deref());
    if let Some(orig_lang) = tv.original_language.as_deref() {
        push_unique_localized(&mut titles, orig_lang, tv.original_name.as_deref());
    }
    let mut synopses = Vec::new();
    push_unique_localized(&mut synopses, primary_lang, tv.overview.as_deref());

    if let Some(translations) = &tv.translations {
        for entry in &translations.translations {
            let lang =
                format_translation_lang(entry.iso_639_1.as_deref(), entry.iso_3166_1.as_deref());
            if let Some(data) = &entry.data {
                push_unique_localized(&mut titles, &lang, data.name.as_deref());
                push_unique_localized(&mut synopses, &lang, data.overview.as_deref());
            }
        }
    }

    let release_year = tv.first_air_date.as_deref().and_then(parse_year_prefix);
    let started_at = tv.first_air_date.as_deref().and_then(parse_iso_date);
    let ended_at = tv.last_air_date.as_deref().and_then(parse_iso_date);

    let runtime_minutes = tv
        .episode_run_time
        .first()
        .copied()
        .or_else(|| tv.last_episode_to_air.as_ref().and_then(|e| e.runtime));

    let genres = tv
        .genres
        .iter()
        .map(|g| g.name.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();

    let tags = tv
        .keywords
        .as_ref()
        .map(|kw| {
            kw.results
                .iter()
                .map(|k| k.name.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let studios = dedup_names(
        tv.networks
            .iter()
            .chain(tv.production_companies.iter())
            .map(|c| c.name.as_str()),
    );

    let artwork = collect_artwork(
        image_base,
        tv.poster_path.as_deref(),
        tv.backdrop_path.as_deref(),
    );

    MediaMetadata {
        domain: EnumValue::from(domain),
        external_ids,
        anime_format: EnumValue::from(AnimeFormat::ANIME_FORMAT_UNSPECIFIED),
        release_status: EnumValue::from(map_tv_status(tv.status.as_deref())),
        titles,
        synopses,
        release_year,
        started_at: started_at
            .map(MessageField::some)
            .unwrap_or_else(MessageField::none),
        ended_at: ended_at
            .map(MessageField::some)
            .unwrap_or_else(MessageField::none),
        total_episodes: tv.number_of_episodes,
        runtime_seconds: runtime_minutes.map(|m| m.saturating_mul(60)),
        genres,
        tags,
        studios,
        community_score: tv.vote_average,
        artwork,
        relations: Vec::new(),
        is_adult: tv.adult.unwrap_or(false),
        ..Default::default()
    }
}

fn map_episode_node(
    ep: &TmdbEpisodeNode,
    fallback_season: u32,
    image_base: &str,
    primary_lang: &str,
) -> EpisodeMetadata {
    let season_number = ep.season_number.unwrap_or(fallback_season);
    let kind = if season_number == 0 {
        EpisodeKind::EPISODE_KIND_SPECIAL
    } else {
        EpisodeKind::EPISODE_KIND_REGULAR
    };

    let mut titles = Vec::new();
    push_unique_localized(&mut titles, primary_lang, ep.name.as_deref());

    let mut synopses = Vec::new();
    push_unique_localized(&mut synopses, primary_lang, ep.overview.as_deref());

    let aired_at = ep.air_date.as_deref().and_then(parse_iso_date);

    let mut artwork = Vec::new();
    if let Some(url) = resolve_image_url(image_base, ep.still_path.as_deref()) {
        artwork.push(Artwork {
            kind: "still".to_owned(),
            url,
            language: String::new(),
            source_plugin_id: PLUGIN_ID.to_owned(),
            ..Default::default()
        });
    }

    EpisodeMetadata {
        episode_ref: MessageField::some(EpisodeRef {
            canonical_episode_id: String::new(),
            canonical_media_id: String::new(),
            kind: EnumValue::from(kind),
            season_number: Some(season_number),
            episode_number: ep.episode_number,
            absolute_number: None,
            external_ids: vec![make_external_id(
                TMDB_PROVIDER,
                MediaDomain::MEDIA_DOMAIN_SHOW,
                ep.id.to_string(),
                1.0,
            )],
            ..Default::default()
        }),
        titles,
        synopses,
        aired_at: aired_at
            .map(MessageField::some)
            .unwrap_or_else(MessageField::none),
        runtime_seconds: ep.runtime.map(|m| m.saturating_mul(60)),
        artwork,
        ..Default::default()
    }
}

fn map_search_item(
    item: &TmdbSearchItem,
    domain: MediaDomain,
    image_base: &str,
    primary_lang: &str,
) -> MediaMetadata {
    let (primary_title, orig_title, date_str) = match domain {
        MediaDomain::MEDIA_DOMAIN_MOVIE => (
            item.title.as_deref().or(item.name.as_deref()),
            item.original_title
                .as_deref()
                .or(item.original_name.as_deref()),
            item.release_date
                .as_deref()
                .or(item.first_air_date.as_deref()),
        ),
        _ => (
            item.name.as_deref().or(item.title.as_deref()),
            item.original_name
                .as_deref()
                .or(item.original_title.as_deref()),
            item.first_air_date
                .as_deref()
                .or(item.release_date.as_deref()),
        ),
    };

    let mut titles = Vec::new();
    push_unique_localized(&mut titles, primary_lang, primary_title);
    if let Some(orig_lang) = item.original_language.as_deref() {
        push_unique_localized(&mut titles, orig_lang, orig_title);
    }

    let mut synopses = Vec::new();
    push_unique_localized(&mut synopses, primary_lang, item.overview.as_deref());

    let release_year = date_str.and_then(parse_year_prefix);
    let started_at = date_str.and_then(parse_iso_date);

    let artwork = collect_artwork(
        image_base,
        item.poster_path.as_deref(),
        item.backdrop_path.as_deref(),
    );

    MediaMetadata {
        domain: EnumValue::from(domain),
        external_ids: vec![make_external_id(
            TMDB_PROVIDER,
            domain,
            item.id.to_string(),
            1.0,
        )],
        anime_format: EnumValue::from(AnimeFormat::ANIME_FORMAT_UNSPECIFIED),
        release_status: EnumValue::from(ReleaseStatus::RELEASE_STATUS_UNSPECIFIED),
        titles,
        synopses,
        release_year,
        started_at: started_at
            .map(MessageField::some)
            .unwrap_or_else(MessageField::none),
        ended_at: MessageField::none(),
        community_score: item.vote_average,
        artwork,
        is_adult: item.adult.unwrap_or(false),
        ..Default::default()
    }
}

fn make_external_id(
    provider: &str,
    domain: MediaDomain,
    value: String,
    confidence: f32,
) -> ExternalId {
    ExternalId {
        provider: provider.to_owned(),
        domain: EnumValue::from(domain),
        value,
        confidence,
        source_plugin_id: PLUGIN_ID.to_owned(),
        ..Default::default()
    }
}

fn collect_artwork(
    image_base: &str,
    poster_path: Option<&str>,
    backdrop_path: Option<&str>,
) -> Vec<Artwork> {
    let mut artwork = Vec::new();
    if let Some(url) = resolve_image_url(image_base, poster_path) {
        artwork.push(Artwork {
            kind: "poster".to_owned(),
            url,
            language: String::new(),
            source_plugin_id: PLUGIN_ID.to_owned(),
            ..Default::default()
        });
    }
    if let Some(url) = resolve_image_url(image_base, backdrop_path) {
        artwork.push(Artwork {
            kind: "backdrop".to_owned(),
            url,
            language: String::new(),
            source_plugin_id: PLUGIN_ID.to_owned(),
            ..Default::default()
        });
    }
    artwork
}

fn resolve_image_url(image_base: &str, raw_path: Option<&str>) -> Option<String> {
    let trimmed = raw_path?.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Some(trimmed.to_owned());
    }
    let base = image_base.trim_end_matches('/');
    if trimmed.starts_with('/') {
        Some(format!("{base}{trimmed}"))
    } else {
        Some(format!("{base}/{trimmed}"))
    }
}

fn dedup_names<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for raw in names {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

fn push_unique_localized(out: &mut Vec<LocalizedText>, language: &str, value: Option<&str>) {
    let Some(val) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    let lang = language.trim();
    if out
        .iter()
        .any(|existing| existing.language.eq_ignore_ascii_case(lang) && existing.value == val)
    {
        return;
    }
    out.push(LocalizedText {
        language: lang.to_owned(),
        value: val.to_owned(),
        ..Default::default()
    });
}

fn format_translation_lang(iso_639_1: Option<&str>, iso_3166_1: Option<&str>) -> String {
    let lang = iso_639_1.map(str::trim).unwrap_or_default();
    if lang.is_empty() {
        return String::new();
    }
    match iso_3166_1.map(str::trim).filter(|r| !r.is_empty()) {
        Some(region)
            if !region.eq_ignore_ascii_case("US") && !region.eq_ignore_ascii_case(lang) =>
        {
            format!(
                "{}-{}",
                lang.to_ascii_lowercase(),
                region.to_ascii_uppercase()
            )
        }
        _ => lang.to_ascii_lowercase(),
    }
}

fn effective_language(config: &TmdbConfig, preferred: &[String]) -> String {
    preferred
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| config.default_language.clone())
}

fn normalize_language_tag(raw: &str) -> String {
    let trimmed = raw.trim();
    match trimmed.split_once('-') {
        Some((lang, _)) if !lang.is_empty() => lang.to_ascii_lowercase(),
        _ => trimmed.to_ascii_lowercase(),
    }
}

/// Map a TMDB movie status string to Suyori's [`ReleaseStatus`].
pub fn map_movie_status(raw: Option<&str>) -> ReleaseStatus {
    match raw.unwrap_or_default().trim() {
        "Released" => ReleaseStatus::RELEASE_STATUS_FINISHED,
        "Rumored" | "Planned" | "In Production" | "Post Production" => {
            ReleaseStatus::RELEASE_STATUS_NOT_YET_RELEASED
        }
        "Canceled" => ReleaseStatus::RELEASE_STATUS_CANCELLED,
        _ => ReleaseStatus::RELEASE_STATUS_UNSPECIFIED,
    }
}

/// Map a TMDB TV status string to Suyori's [`ReleaseStatus`].
pub fn map_tv_status(raw: Option<&str>) -> ReleaseStatus {
    match raw.unwrap_or_default().trim() {
        "Returning Series" | "In Production" => ReleaseStatus::RELEASE_STATUS_RELEASING,
        "Ended" => ReleaseStatus::RELEASE_STATUS_FINISHED,
        "Planned" | "Pilot" => ReleaseStatus::RELEASE_STATUS_NOT_YET_RELEASED,
        "Canceled" => ReleaseStatus::RELEASE_STATUS_CANCELLED,
        _ => ReleaseStatus::RELEASE_STATUS_UNSPECIFIED,
    }
}

fn parse_year_prefix(date: &str) -> Option<u32> {
    let trimmed = date.trim();
    let year_part = trimmed.split('-').next()?;
    if year_part.len() != 4 {
        return None;
    }
    year_part.parse().ok()
}

fn parse_iso_date(raw: &str) -> Option<Timestamp> {
    let trimmed = raw.trim();
    let mut parts = trimmed.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month_num: u8 = parts.next()?.parse().ok()?;
    let day: u8 = parts.next()?.parse().ok()?;
    let month = Month::try_from(month_num).ok()?;
    let date = Date::from_calendar_date(year, month, day).ok()?;
    let dt = date.midnight().assume_utc();
    Some(Timestamp {
        seconds: dt.unix_timestamp(),
        nanos: 0,
        ..Default::default()
    })
}

fn build_page_meta(
    current_page: u32,
    total_pages: Option<u32>,
    total_results: Option<u64>,
) -> PageMeta {
    let next_page_token = match total_pages {
        Some(total) if current_page < total => current_page.saturating_add(1).to_string(),
        _ => String::new(),
    };
    PageMeta {
        next_page_token,
        total_size: total_results,
    }
}

fn parse_rate_limit_headers(headers: &reqwest::header::HeaderMap) -> Option<RateLimitSnapshot> {
    let limit = header_u32(headers, "x-ratelimit-limit")?;
    let remaining = header_u32(headers, "x-ratelimit-remaining").unwrap_or(0);

    let reset_at = if let Some(epoch_secs) = header_i64(headers, "x-ratelimit-reset") {
        Some(Timestamp {
            seconds: epoch_secs,
            nanos: 0,
            ..Default::default()
        })
    } else if let Some(retry_after) = header_u64(headers, "retry-after") {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        Some(Timestamp {
            seconds: i64::try_from(now.saturating_add(retry_after)).unwrap_or(i64::MAX),
            nanos: 0,
            ..Default::default()
        })
    } else {
        None
    };

    Some(RateLimitSnapshot {
        limit,
        remaining,
        reset_at,
    })
}

fn header_u32(headers: &reqwest::header::HeaderMap, name: &str) -> Option<u32> {
    headers.get(name)?.to_str().ok()?.trim().parse().ok()
}

fn header_u64(headers: &reqwest::header::HeaderMap, name: &str) -> Option<u64> {
    headers.get(name)?.to_str().ok()?.trim().parse().ok()
}

fn header_i64(headers: &reqwest::header::HeaderMap, name: &str) -> Option<i64> {
    headers.get(name)?.to_str().ok()?.trim().parse().ok()
}
