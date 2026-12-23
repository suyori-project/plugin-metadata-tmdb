//! Fields read from the TMDB REST responses.

use serde::{Deserialize, Deserializer};

fn null_to_empty<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbNamedItem {
    #[serde(default)]
    pub(super) id: Option<u64>,
    #[serde(default)]
    pub(super) name: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbExternalIds {
    #[serde(default)]
    pub(super) imdb_id: Option<String>,
    #[serde(default)]
    pub(super) tvdb_id: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbTranslationsEnvelope {
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) translations: Vec<TmdbTranslationEntry>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbTranslationEntry {
    #[serde(default)]
    pub(super) iso_639_1: Option<String>,
    #[serde(default)]
    pub(super) iso_3166_1: Option<String>,
    #[serde(default)]
    pub(super) data: Option<TmdbTranslationData>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbTranslationData {
    #[serde(default)]
    pub(super) title: Option<String>,
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(default)]
    pub(super) overview: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbMovieKeywords {
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) keywords: Vec<TmdbNamedItem>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbTvKeywords {
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) results: Vec<TmdbNamedItem>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbMovieDetails {
    pub(super) id: u64,
    #[serde(default)]
    pub(super) title: Option<String>,
    #[serde(default)]
    pub(super) original_title: Option<String>,
    #[serde(default)]
    pub(super) original_language: Option<String>,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) origin_country: Vec<String>,
    #[serde(default)]
    pub(super) overview: Option<String>,
    #[serde(default)]
    pub(super) release_date: Option<String>,
    #[serde(default)]
    pub(super) status: Option<String>,
    #[serde(default)]
    pub(super) runtime: Option<u32>,
    #[serde(default)]
    pub(super) vote_average: Option<f32>,
    #[serde(default)]
    pub(super) adult: Option<bool>,
    #[serde(default)]
    pub(super) poster_path: Option<String>,
    #[serde(default)]
    pub(super) backdrop_path: Option<String>,
    #[serde(default)]
    pub(super) imdb_id: Option<String>,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) genres: Vec<TmdbNamedItem>,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) production_companies: Vec<TmdbNamedItem>,
    #[serde(default)]
    pub(super) external_ids: Option<TmdbExternalIds>,
    #[serde(default)]
    pub(super) translations: Option<TmdbTranslationsEnvelope>,
    #[serde(default)]
    pub(super) keywords: Option<TmdbMovieKeywords>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbSeasonSummary {
    pub(super) season_number: u32,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbEpisodeSummary {
    pub(super) runtime: Option<u32>,
    pub(super) show_id: Option<u64>,
    pub(super) episode_number: Option<u32>,
    pub(super) air_date: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbTvDetails {
    pub(super) id: u64,
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(default)]
    pub(super) original_name: Option<String>,
    #[serde(default)]
    pub(super) original_language: Option<String>,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) origin_country: Vec<String>,
    #[serde(default)]
    pub(super) overview: Option<String>,
    #[serde(default)]
    pub(super) first_air_date: Option<String>,
    #[serde(default)]
    pub(super) last_air_date: Option<String>,
    #[serde(default)]
    pub(super) status: Option<String>,
    #[serde(default)]
    pub(super) number_of_episodes: Option<u32>,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) episode_run_time: Vec<u32>,
    #[serde(default)]
    pub(super) last_episode_to_air: Option<TmdbEpisodeSummary>,
    #[serde(default)]
    pub(super) next_episode_to_air: Option<TmdbEpisodeSummary>,
    #[serde(default)]
    pub(super) vote_average: Option<f32>,
    #[serde(default)]
    pub(super) adult: Option<bool>,
    #[serde(default)]
    pub(super) poster_path: Option<String>,
    #[serde(default)]
    pub(super) backdrop_path: Option<String>,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) genres: Vec<TmdbNamedItem>,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) networks: Vec<TmdbNamedItem>,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) production_companies: Vec<TmdbNamedItem>,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) seasons: Vec<TmdbSeasonSummary>,
    #[serde(default)]
    pub(super) external_ids: Option<TmdbExternalIds>,
    #[serde(default)]
    pub(super) translations: Option<TmdbTranslationsEnvelope>,
    #[serde(default)]
    pub(super) keywords: Option<TmdbTvKeywords>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbSeasonDetails {
    pub(super) season_number: u32,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) episodes: Vec<TmdbEpisodeNode>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbEpisodeNode {
    pub(super) id: u64,
    #[serde(default)]
    pub(super) show_id: Option<u64>,
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(default)]
    pub(super) overview: Option<String>,
    #[serde(default)]
    pub(super) air_date: Option<String>,
    #[serde(default)]
    pub(super) episode_number: u32,
    #[serde(default)]
    pub(super) season_number: Option<u32>,
    #[serde(default)]
    pub(super) runtime: Option<u32>,
    #[serde(default)]
    pub(super) still_path: Option<String>,
    #[serde(default)]
    pub(super) external_ids: Option<TmdbExternalIds>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbFindResponse {
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) movie_results: Vec<TmdbIdOnly>,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) tv_results: Vec<TmdbIdOnly>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbIdOnly {
    pub(super) id: u64,
}

#[derive(Debug, Deserialize)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
pub(super) struct TmdbPagedResponse<T> {
    #[serde(default)]
    pub(super) page: Option<u32>,
    #[serde(default)]
    pub(super) total_pages: Option<u32>,
    #[serde(default)]
    pub(super) total_results: Option<u64>,
    pub(super) results: Vec<T>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TmdbSearchItem {
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) genre_ids: Vec<u64>,
    pub(super) id: u64,
    #[serde(default)]
    pub(super) media_type: Option<String>,
    #[serde(default)]
    pub(super) title: Option<String>,
    #[serde(default)]
    pub(super) original_title: Option<String>,
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(default)]
    pub(super) original_name: Option<String>,
    #[serde(default)]
    pub(super) original_language: Option<String>,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub(super) origin_country: Vec<String>,
    #[serde(default)]
    pub(super) overview: Option<String>,
    #[serde(default)]
    pub(super) release_date: Option<String>,
    #[serde(default)]
    pub(super) first_air_date: Option<String>,
    #[serde(default)]
    pub(super) vote_average: Option<f32>,
    #[serde(default)]
    pub(super) adult: Option<bool>,
    #[serde(default)]
    pub(super) poster_path: Option<String>,
    #[serde(default)]
    pub(super) backdrop_path: Option<String>,
}
