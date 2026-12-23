//! Mapping from full movie, series and episode responses.

use suyori_contracts::buffa::{EnumValue, MessageField};
use suyori_contracts::suyori::common::v1::{
    AnimeFormat, Artwork, EpisodeKind, EpisodeRef, MediaDomain,
};
use suyori_contracts::suyori::plugin::v1::{EpisodeMetadata, MediaMetadata};

use super::fields::*;
use super::wire::{TmdbEpisodeNode, TmdbMovieDetails, TmdbTvDetails};
use super::{IMDB_PROVIDER, PLUGIN_ID, TMDB_PROVIDER, TVDB_PROVIDER};

pub(super) fn map_movie_details(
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
    if let Some(imdb) = imdb_id.and_then(normalize_imdb_id) {
        external_ids.push(make_external_id(IMDB_PROVIDER, domain, imdb, 0.95));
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

    let (artwork, backdrop_url) = collect_artwork(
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
        backdrop_url,
        relations: Vec::new(),
        is_adult: movie.adult.unwrap_or(false),
        ..Default::default()
    }
}

pub(super) fn map_tv_details(
    tv: &TmdbTvDetails,
    image_base: &str,
    primary_lang: &str,
) -> MediaMetadata {
    let domain = MediaDomain::MEDIA_DOMAIN_SHOW;
    let mut external_ids = vec![make_external_id(
        TMDB_PROVIDER,
        domain,
        tv.id.to_string(),
        1.0,
    )];

    if let Some(ext) = &tv.external_ids {
        if let Some(imdb) = ext.imdb_id.as_deref().and_then(normalize_imdb_id) {
            external_ids.push(make_external_id(IMDB_PROVIDER, domain, imdb, 0.95));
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

    let next = tv
        .next_episode_to_air
        .as_ref()
        .filter(|episode| episode.show_id.is_none_or(|id| id == tv.id));
    let next_airing_episode = next.and_then(|ep| ep.episode_number).filter(|n| *n > 0);
    let next_airing_at = next
        .and_then(|ep| ep.air_date.as_deref())
        .and_then(parse_iso_date);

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

    let (artwork, backdrop_url) = collect_artwork(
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
        next_airing_episode,
        next_airing_at: next_airing_at.into(),
        runtime_seconds: runtime_minutes.map(|m| m.saturating_mul(60)),
        genres,
        tags,
        studios,
        community_score: tv.vote_average,
        artwork,
        backdrop_url,
        relations: Vec::new(),
        is_adult: tv.adult.unwrap_or(false),
        ..Default::default()
    }
}

pub(super) fn map_episode_node(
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
    let still_url = resolve_image_url(image_base, ep.still_path.as_deref());
    if let Some(url) = &still_url {
        artwork.push(Artwork {
            kind: "still".to_owned(),
            url: url.clone(),
            language: String::new(),
            source_plugin_id: PLUGIN_ID.to_owned(),
            ..Default::default()
        });
    }

    let mut external_ids = vec![make_episode_external_id(
        TMDB_PROVIDER,
        MediaDomain::MEDIA_DOMAIN_SHOW,
        ep.id.to_string(),
        1.0,
    )];
    if let Some(imdb) = ep
        .external_ids
        .as_ref()
        .and_then(|ext| ext.imdb_id.as_deref())
        .and_then(normalize_imdb_id)
    {
        external_ids.push(make_episode_external_id(
            IMDB_PROVIDER,
            MediaDomain::MEDIA_DOMAIN_SHOW,
            imdb,
            0.95,
        ));
    }

    EpisodeMetadata {
        episode_ref: MessageField::some(EpisodeRef {
            canonical_episode_id: String::new(),
            canonical_media_id: String::new(),
            kind: EnumValue::from(kind),
            season_number: Some(season_number),
            episode_number: Some(ep.episode_number),
            absolute_number: None,
            external_ids,
            ..Default::default()
        }),
        titles,
        synopses,
        still_url,
        aired_at: aired_at.into(),
        runtime_seconds: ep.runtime.map(|m| m.saturating_mul(60)),
        artwork,
        ..Default::default()
    }
}
