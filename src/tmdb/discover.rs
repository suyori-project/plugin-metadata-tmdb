//! TMDB search, catalogs and recommendations.

use std::collections::HashMap;

use suyori_contracts::buffa::{EnumValue, MessageField};
use suyori_contracts::suyori::common::v1::{AnimeFormat, ExternalId, MediaDomain, ReleaseStatus};
use suyori_contracts::suyori::plugin::v1::{CatalogEntry, MediaMetadata};

use super::fields::*;
use super::wire::{TmdbPagedResponse, TmdbSearchItem};
use super::{PageMeta, TMDB_PROVIDER, TmdbError, TmdbRequestContext, get_json};
use crate::service::{
    CATALOG_POPULAR_MOVIES, CATALOG_POPULAR_SHOWS, CATALOG_TRENDING_MOVIES, CATALOG_TRENDING_SHOWS,
};

/// Search TMDB movies and/or non-anime TV shows.
pub async fn search_media(
    ctx: &TmdbRequestContext<'_>,
    domain: MediaDomain,
    query_text: &str,
    release_year: Option<u32>,
    page_num: u32,
) -> Result<(Vec<MediaMetadata>, PageMeta), TmdbError> {
    if release_year.is_some_and(|year| !(1000..=9999).contains(&year)) {
        return Err(TmdbError::InvalidArgument(
            "release_year must be a four-digit year".into(),
        ));
    }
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
    let items = response
        .results
        .iter()
        .filter_map(|item| {
            let actual = item.domain(domain)?;
            // Multi-search has no upstream year parameter. Use the date for the
            // matching domain and discard unknown dates when a year is requested.
            if let Some(year) = release_year {
                let date = if actual == MediaDomain::MEDIA_DOMAIN_MOVIE {
                    item.release_date.as_deref()
                } else {
                    item.first_air_date.as_deref()
                };
                if date.and_then(parse_year_prefix) != Some(year) {
                    return None;
                }
            }
            Some(map_search_item(
                item,
                actual,
                &ctx.config.image_base,
                &primary_lang_tag,
            ))
        })
        .collect::<Vec<_>>();
    let page = response.page_meta(page_num, items.len())?;
    Ok((items, page))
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

    let response: TmdbPagedResponse<TmdbSearchItem> = get_json(ctx, &path, &params).await?;
    response.entries(domain, reason, page_num)
}

pub(crate) async fn recommendations(
    ctx: &TmdbRequestContext<'_>,
    domain: MediaDomain,
    seed: &ExternalId,
    page_num: u32,
) -> Result<(Vec<CatalogEntry>, PageMeta), TmdbError> {
    let category = match domain {
        MediaDomain::MEDIA_DOMAIN_MOVIE => "movie",
        MediaDomain::MEDIA_DOMAIN_SHOW => "tv",
        _ => {
            return Err(TmdbError::InvalidArgument(
                "recommendations require Show or Movie".into(),
            ));
        }
    };
    // Domain labels from a caller cannot establish that the seed is non-anime.
    let details = super::fetch_media_metadata(ctx, domain, seed, &[]).await?;
    let seed_id = details
        .external_ids
        .iter()
        .find(|id| id.provider == TMDB_PROVIDER)
        .ok_or_else(|| TmdbError::Upstream("missing TMDB seed ID".into()))?;
    let path = format!("/{category}/{}/recommendations", seed_id.value);
    let response: TmdbPagedResponse<TmdbSearchItem> = get_json(
        ctx,
        &path,
        &[
            ("language", &ctx.config.default_language),
            ("page", &page_num.to_string()),
        ],
    )
    .await?;
    response.entries(domain, "Recommended by TMDB", page_num)
}

impl TmdbPagedResponse<TmdbSearchItem> {
    fn entries(
        &self,
        domain: MediaDomain,
        reason: &str,
        page: u32,
    ) -> Result<(Vec<CatalogEntry>, PageMeta), TmdbError> {
        let entries = self
            .results
            .iter()
            .filter(|item| item.domain(domain) == Some(domain))
            .map(|item| CatalogEntry {
                external_id: MessageField::some(make_external_id(
                    TMDB_PROVIDER,
                    domain,
                    item.id.to_string(),
                    1.0,
                )),
                score_hint: item.vote_average,
                reason: reason.to_owned(),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let meta = self.page_meta(page, entries.len())?;
        Ok((entries, meta))
    }

    fn page_meta(&self, requested: u32, kept: usize) -> Result<PageMeta, TmdbError> {
        if self.page.is_some_and(|n| n != requested) {
            return Err(TmdbError::Upstream("TMDB returned a different page".into()));
        }
        let next_page_token = match self.total_pages {
            Some(total) if requested < total.min(super::MAX_PAGE) => (requested + 1).to_string(),
            _ => String::new(),
        };
        // Never report a known unfiltered total as a count of matching entries.
        let total_size = if kept == self.results.len() {
            self.total_results
        } else if self.total_pages == Some(1) {
            Some(kept as u64)
        } else {
            None
        };
        Ok(PageMeta {
            next_page_token,
            total_size,
        })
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

    let (artwork, backdrop_url) = collect_artwork(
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
        backdrop_url,
        is_adult: item.adult.unwrap_or(false),
        ..Default::default()
    }
}
