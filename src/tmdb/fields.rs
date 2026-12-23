//! Common metadata field mappings.

use std::collections::BTreeSet;

use suyori_contracts::buffa::EnumValue;
use suyori_contracts::buffa_types::google::protobuf::Timestamp;
use suyori_contracts::suyori::common::v1::{
    Artwork, ExternalId, LocalizedText, MediaDomain, ReleaseStatus,
};
use time::{Date, Month};

use crate::config::TmdbConfig;
use crate::service::PLUGIN_ID;

pub(super) fn make_external_id(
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

pub(super) fn make_episode_external_id(
    provider: &str,
    domain: MediaDomain,
    value: String,
    confidence: f32,
) -> ExternalId {
    ExternalId {
        globally_unique_episode_id: true,
        ..make_external_id(provider, domain, value, confidence)
    }
}

pub(super) fn normalize_imdb_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let digits = trimmed.strip_prefix("tt")?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(trimmed)
}

pub(super) fn collect_artwork(
    image_base: &str,
    poster_path: Option<&str>,
    backdrop_path: Option<&str>,
) -> (Vec<Artwork>, Option<String>) {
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
    let backdrop_url = resolve_image_url(image_base, backdrop_path);
    if let Some(url) = &backdrop_url {
        artwork.push(Artwork {
            kind: "backdrop".to_owned(),
            url: url.clone(),
            language: String::new(),
            source_plugin_id: PLUGIN_ID.to_owned(),
            ..Default::default()
        });
    }
    (artwork, backdrop_url)
}

pub(super) fn resolve_image_url(image_base: &str, raw_path: Option<&str>) -> Option<String> {
    let trimmed = raw_path?.trim();
    if trimmed.trim_matches('/').is_empty() {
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

pub(super) fn dedup_names<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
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

pub(super) fn push_unique_localized(
    out: &mut Vec<LocalizedText>,
    language: &str,
    value: Option<&str>,
) {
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

pub(super) fn format_translation_lang(iso_639_1: Option<&str>, iso_3166_1: Option<&str>) -> String {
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

pub(super) fn effective_language(config: &TmdbConfig, preferred: &[String]) -> String {
    preferred
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| config.default_language.clone())
}

pub(super) fn normalize_language_tag(raw: &str) -> String {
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

pub(super) fn parse_year_prefix(date: &str) -> Option<u32> {
    let trimmed = date.trim();
    let year_part = trimmed.split('-').next()?;
    if year_part.len() != 4 {
        return None;
    }
    year_part.parse().ok()
}

pub(super) fn parse_iso_date(raw: &str) -> Option<Timestamp> {
    let trimmed = raw.trim();
    // A TMDB calendar date needs a complete YYYY-MM-DD value.
    let mut parts = trimmed.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some()
        || (year.len(), month.len(), day.len()) != (4, 2, 2)
        || ![year, month, day]
            .iter()
            .all(|s| s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let year = year.parse::<i32>().ok().filter(|y| *y > 0)?;
    let month_num: u8 = month.parse().ok()?;
    let day: u8 = day.parse().ok()?;
    let month = Month::try_from(month_num).ok()?;
    let date = Date::from_calendar_date(year, month, day).ok()?;
    let dt = date.midnight().assume_utc();
    Some(Timestamp {
        seconds: dt.unix_timestamp(),
        nanos: 0,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_dates_are_midnight_utc_and_unscheduled_values_stay_absent() {
        let leap_day = parse_iso_date(" 2024-02-29 ").expect("calendar date");
        assert_eq!((leap_day.seconds, leap_day.nanos), (1_709_164_800, 0));
        for unknown in [
            "",
            "TBA",
            "2024",
            "0000-01-01",
            "2023-02-29",
            "2024-00-00",
            "2024-01-1",
            "2024-01-01-extra",
            "2024-01-01T12:00:00Z",
        ] {
            assert!(parse_iso_date(unknown).is_none(), "{unknown}");
        }
    }

    #[test]
    fn image_base_and_optional_artwork_agree() {
        let base = "https://images.example.org/w780/";
        let (art, backdrop) = collect_artwork(base, Some("/poster.jpg"), Some(" backdrop.jpg "));
        assert_eq!(
            backdrop.as_deref(),
            Some("https://images.example.org/w780/backdrop.jpg")
        );
        assert_eq!(art[1].url, backdrop.expect("dedicated backdrop"));
        for invalid in [None, Some(" "), Some("/")] {
            let (art, backdrop) = collect_artwork(base, Some("/poster.jpg"), invalid);
            assert_eq!(art.len(), 1);
            assert!(backdrop.is_none());
            assert!(resolve_image_url(base, invalid).is_none());
        }
    }

    #[test]
    fn episode_external_ids_normalize_imdb_and_mark_global_scope() {
        let ep_tmdb = make_episode_external_id(
            "tmdb",
            MediaDomain::MEDIA_DOMAIN_SHOW,
            "63056".to_owned(),
            1.0,
        );
        assert!(ep_tmdb.globally_unique_episode_id);
        assert_eq!(
            normalize_imdb_id(" TT0959621 ").as_deref(),
            Some("tt0959621")
        );
        assert_eq!(normalize_imdb_id("0959621"), None);
        assert_eq!(normalize_imdb_id("tt"), None);
        assert_eq!(normalize_imdb_id("ttabc"), None);
    }
}
