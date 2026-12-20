//! Domain filtering for compact and detailed TMDB records.

use suyori_contracts::suyori::common::v1::MediaDomain;

use super::TmdbError;
use super::wire::{TmdbNamedItem, TmdbSearchItem};

const ANIMATION: u64 = 16;

fn japanese(language: Option<&str>, countries: &[String]) -> bool {
    language.is_some_and(|v| v.eq_ignore_ascii_case("ja"))
        || countries.iter().any(|v| v.eq_ignore_ascii_case("JP"))
}

impl TmdbSearchItem {
    pub(super) fn domain(&self, requested: MediaDomain) -> Option<MediaDomain> {
        // List responses carry numeric genres. Names are localized and often absent.
        if self.id == 0
            || (self.genre_ids.contains(&ANIMATION)
                && japanese(self.original_language.as_deref(), &self.origin_country))
        {
            return None;
        }
        match (requested, self.media_type.as_deref()) {
            (MediaDomain::MEDIA_DOMAIN_SHOW, None | Some("tv"))
            | (MediaDomain::MEDIA_DOMAIN_UNSPECIFIED, Some("tv")) => {
                Some(MediaDomain::MEDIA_DOMAIN_SHOW)
            }
            (MediaDomain::MEDIA_DOMAIN_MOVIE, None | Some("movie"))
            | (MediaDomain::MEDIA_DOMAIN_UNSPECIFIED, Some("movie")) => {
                Some(MediaDomain::MEDIA_DOMAIN_MOVIE)
            }
            _ => None,
        }
    }
}

pub(super) fn check_details(
    requested: u64,
    actual: u64,
    language: Option<&str>,
    countries: &[String],
    genres: &[TmdbNamedItem],
    keywords: &[TmdbNamedItem],
) -> Result<(), TmdbError> {
    if actual != requested {
        return Err(TmdbError::Upstream(
            "TMDB returned a different media ID".into(),
        ));
    }
    let animated = genres
        .iter()
        .any(|g| g.id == Some(ANIMATION) || g.name.eq_ignore_ascii_case("animation"));
    if (animated && japanese(language, countries))
        || keywords
            .iter()
            .chain(genres)
            .any(|tag| tag.name.trim().eq_ignore_ascii_case("anime"))
    {
        return Err(TmdbError::NotFound(
            "entry is outside the requested media domain".into(),
        ));
    }
    Ok(())
}
