//! Integration tests for `suyori-plugin-metadata-tmdb` against a loopback mock TMDB REST server.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::routing::get;
use axum::{Json, Router as AxumRouter};
use http::Uri;
use serde_json::{Value, json};
use suyori_contracts::buffa::{EnumValue, MessageField};
use suyori_contracts::connectrpc::client::{ClientConfig, ServiceTransport};
use suyori_contracts::connectrpc::{ConnectRpcService, ErrorCode, Protocol};
use suyori_contracts::suyori::common::v1::{
    EpisodeKind, ExternalId, MediaDomain, PageRequest, ReleaseStatus,
};
use suyori_contracts::suyori::plugin::v1::{
    BatchGetMediaMetadataRequest, CatalogPluginServiceClient, FetchCatalogRequest,
    GetEpisodesMetadataRequest, GetManifestRequest, GetMediaMetadataRequest,
    GetMetadataCapabilitiesRequest, GetRateLimitStatusRequest, ListCatalogDefinitionsRequest,
    MetadataPluginServiceClient, PluginCategory, PluginServiceClient, SearchMediaMetadataRequest,
};
use suyori_plugin_metadata_tmdb::{
    CATALOG_POPULAR_MOVIES, CATALOG_POPULAR_SHOWS, CATALOG_TRENDING_MOVIES, CATALOG_TRENDING_SHOWS,
    TmdbAuthMode, TmdbConfig, build_router,
};
use suyori_plugin_sdk::conformance::assert_plugin_conformance;
use tokio::net::TcpListener;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempSecretFile {
    path: PathBuf,
}

impl TempSecretFile {
    fn new(contents: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "suyori-tmdb-test-secret-{}-{id}.txt",
            std::process::id()
        ));
        std::fs::write(&path, contents).expect("write temp secret file");
        Self { path }
    }

    fn file_uri(&self) -> String {
        format!("file://{}", self.path.display())
    }
}

impl Drop for TempSecretFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[derive(Clone)]
struct MockAuthExpectation {
    expected_bearer: Option<String>,
    expected_api_key: Option<String>,
}

fn rate_limit_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("x-ratelimit-limit", HeaderValue::from_static("40"));
    headers.insert("x-ratelimit-remaining", HeaderValue::from_static("37"));
    headers.insert("x-ratelimit-reset", HeaderValue::from_static("1800000240"));
    headers
}

fn verify_auth(
    expected: &MockAuthExpectation,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
) -> Result<(), (StatusCode, HeaderMap, Json<Value>)> {
    if let Some(ref bearer) = expected.expected_bearer {
        let expected_hdr = format!("Bearer {bearer}");
        let actual = headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok());
        if actual != Some(expected_hdr.as_str()) || query.contains_key("api_key") {
            return Err((
                StatusCode::UNAUTHORIZED,
                rate_limit_headers(),
                Json(json!({ "status_message": "Invalid Bearer token" })),
            ));
        }
    }
    if let Some(ref api_key) = expected.expected_api_key {
        let actual = query.get("api_key").map(String::as_str);
        if actual != Some(api_key.as_str())
            || headers.contains_key(axum::http::header::AUTHORIZATION)
        {
            return Err((
                StatusCode::UNAUTHORIZED,
                rate_limit_headers(),
                Json(json!({ "status_message": "Invalid api_key" })),
            ));
        }
    }
    Ok(())
}

async fn spawn_mock_tmdb(auth: MockAuthExpectation) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback mock TMDB");
    let addr = listener.local_addr().expect("read local addr");
    let api_base = format!("http://{addr}/3");

    let app = AxumRouter::new()
        .route("/3/configuration", get(mock_configuration))
        .route("/3/movie/popular", get(mock_popular_movies))
        .route("/3/movie/{id}", get(mock_movie_details))
        .route("/3/tv/popular", get(mock_popular_shows))
        .route("/3/tv/{id}", get(mock_tv_details))
        .route("/3/tv/{id}/season/{season}", get(mock_tv_season))
        .route("/3/find/{external_id}", get(mock_find))
        .route("/3/search/movie", get(mock_search_movie))
        .route("/3/search/tv", get(mock_search_tv))
        .route("/3/search/multi", get(mock_search_multi))
        .route("/3/trending/movie/{window}", get(mock_trending_movies))
        .route("/3/trending/tv/{window}", get(mock_trending_shows))
        .with_state(auth);

    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    (api_base, handle)
}

async fn mock_configuration(
    State(auth): State<MockAuthExpectation>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    (
        StatusCode::OK,
        rate_limit_headers(),
        Json(json!({
            "images": { "secure_base_url": "https://image.tmdb.org/t/p/" }
        })),
    )
}

async fn mock_movie_details(
    State(auth): State<MockAuthExpectation>,
    Path(id): Path<u64>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    if id != 603 {
        return (
            StatusCode::NOT_FOUND,
            rate_limit_headers(),
            Json(json!({ "status_message": "Not found" })),
        );
    }
    (
        StatusCode::OK,
        rate_limit_headers(),
        Json(json!({
            "id": 603,
            "title": "The Matrix",
            "original_title": "The Matrix",
            "original_language": "en",
            "overview": "A hacker discovers the true nature of simulated reality.",
            "release_date": "1999-03-31",
            "status": "Released",
            "runtime": 136,
            "vote_average": 8.2,
            "adult": false,
            "poster_path": "/f89U3ADr1oiB1s9GkdPOEpXUk5H.jpg",
            "backdrop_path": "/icmmSD4vTTDKOq2vvdulafOGw93.jpg",
            "imdb_id": "tt0133093",
            "genres": [
                { "id": 28, "name": "Action" },
                { "id": 878, "name": "Science Fiction" }
            ],
            "production_companies": [
                { "id": 174, "name": "Warner Bros. Pictures" },
                { "id": 79, "name": "Village Roadshow Pictures" }
            ],
            "external_ids": {
                "imdb_id": "tt0133093",
                "tvdb_id": 169
            },
            "keywords": {
                "keywords": [
                    { "id": 310, "name": "artificial intelligence" },
                    { "id": 4565, "name": "dystopia" }
                ]
            },
            "translations": {
                "translations": [
                    {
                        "iso_639_1": "es",
                        "iso_3166_1": "ES",
                        "data": {
                            "title": "Matrix",
                            "overview": "Un programador descubre la verdad sobre la realidad."
                        }
                    }
                ]
            }
        })),
    )
}

async fn mock_tv_details(
    State(auth): State<MockAuthExpectation>,
    Path(id): Path<u64>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    if id != 1396 {
        return (
            StatusCode::NOT_FOUND,
            rate_limit_headers(),
            Json(json!({ "status_message": "Not found" })),
        );
    }
    (
        StatusCode::OK,
        rate_limit_headers(),
        Json(json!({
            "id": 1396,
            "name": "Breaking Bad",
            "original_name": "Breaking Bad",
            "original_language": "en",
            "overview": "A chemistry teacher turns to manufacturing to secure his family's future.",
            "first_air_date": "2008-01-20",
            "last_air_date": "2013-09-29",
            "status": "Ended",
            "number_of_episodes": 62,
            "episode_run_time": [45],
            "vote_average": 8.9,
            "adult": false,
            "poster_path": "/ztkUQFLlC19CCMYHW9o1zWhJRNq.jpg",
            "backdrop_path": "/tsRy63Mu5cu8etL1X7ZLyf7UP1M.jpg",
            "genres": [
                { "id": 18, "name": "Drama" },
                { "id": 80, "name": "Crime" }
            ],
            "networks": [
                { "id": 174, "name": "AMC" }
            ],
            "production_companies": [
                { "id": 11073, "name": "Sony Pictures Television" }
            ],
            "seasons": [
                { "season_number": 0 },
                { "season_number": 1 }
            ],
            "external_ids": {
                "imdb_id": "tt0903747",
                "tvdb_id": 81189
            },
            "keywords": {
                "results": [
                    { "id": 10051, "name": "albuquerque" }
                ]
            },
            "translations": {
                "translations": [
                    {
                        "iso_639_1": "de",
                        "iso_3166_1": "DE",
                        "data": {
                            "name": "Breaking Bad",
                            "overview": "Ein Chemielehrer gerät auf Abwege."
                        }
                    }
                ]
            }
        })),
    )
}

async fn mock_tv_season(
    State(auth): State<MockAuthExpectation>,
    Path((id, season)): Path<(u64, u32)>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    if id != 1396 {
        return (
            StatusCode::NOT_FOUND,
            rate_limit_headers(),
            Json(json!({ "status_message": "Not found" })),
        );
    }
    match season {
        0 => (
            StatusCode::OK,
            rate_limit_headers(),
            Json(json!({
                "season_number": 0,
                "episodes": [
                    {
                        "id": 90001,
                        "name": "Good Cop, Bad Cop",
                        "overview": "Short webisode special.",
                        "air_date": "2009-02-17",
                        "episode_number": 1,
                        "season_number": 0,
                        "runtime": 4,
                        "still_path": "/special01.jpg"
                    }
                ]
            })),
        ),
        1 => (
            StatusCode::OK,
            rate_limit_headers(),
            Json(json!({
                "season_number": 1,
                "episodes": [
                    {
                        "id": 62085,
                        "name": "Pilot",
                        "overview": "Walter White receives a life-changing diagnosis.",
                        "air_date": "2008-01-20",
                        "episode_number": 1,
                        "season_number": 1,
                        "runtime": 58,
                        "still_path": "/ydlY3iPfeOAvu8gVqrxPoMvzNCn.jpg"
                    },
                    {
                        "id": 62086,
                        "name": "Cat's in the Bag...",
                        "overview": "Walt and Jesse deal with the aftermath.",
                        "air_date": "2008-01-27",
                        "episode_number": 2,
                        "season_number": 1,
                        "runtime": 48,
                        "still_path": "/tjWvL42x1r1yM2x3y4z.jpg"
                    }
                ]
            })),
        ),
        _ => (
            StatusCode::NOT_FOUND,
            rate_limit_headers(),
            Json(json!({ "status_message": "Season not found" })),
        ),
    }
}

async fn mock_find(
    State(auth): State<MockAuthExpectation>,
    Path(external_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    if external_id == "tt0133093"
        && query.get("external_source").map(String::as_str) == Some("imdb_id")
    {
        return (
            StatusCode::OK,
            rate_limit_headers(),
            Json(json!({ "movie_results": [{ "id": 603 }], "tv_results": [] })),
        );
    }
    (
        StatusCode::OK,
        rate_limit_headers(),
        Json(json!({ "movie_results": [], "tv_results": [] })),
    )
}

async fn mock_search_movie(
    State(auth): State<MockAuthExpectation>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    assert_eq!(query.get("query").map(String::as_str), Some("Matrix"));
    assert_eq!(query.get("year").map(String::as_str), Some("1999"));
    (
        StatusCode::OK,
        rate_limit_headers(),
        Json(json!({
            "page": 1,
            "total_pages": 2,
            "total_results": 25,
            "results": [
                {
                    "id": 603,
                    "title": "The Matrix",
                    "original_title": "The Matrix",
                    "original_language": "en",
                    "overview": "Simulated reality thriller.",
                    "release_date": "1999-03-31",
                    "vote_average": 8.2,
                    "adult": false,
                    "poster_path": "/poster603.jpg",
                    "backdrop_path": "/backdrop603.jpg"
                }
            ]
        })),
    )
}

async fn mock_search_tv(
    State(auth): State<MockAuthExpectation>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    (
        StatusCode::OK,
        rate_limit_headers(),
        Json(json!({
            "page": 1,
            "total_pages": 1,
            "total_results": 1,
            "results": [
                {
                    "id": 1396,
                    "name": "Breaking Bad",
                    "original_name": "Breaking Bad",
                    "original_language": "en",
                    "overview": "Drama series.",
                    "first_air_date": "2008-01-20",
                    "vote_average": 8.9,
                    "adult": false,
                    "poster_path": "/poster1396.jpg"
                }
            ]
        })),
    )
}

async fn mock_search_multi(
    State(auth): State<MockAuthExpectation>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    (
        StatusCode::OK,
        rate_limit_headers(),
        Json(json!({
            "page": 1,
            "total_pages": 1,
            "total_results": 3,
            "results": [
                { "id": 603, "media_type": "movie", "title": "The Matrix", "release_date": "1999-03-31" },
                { "id": 1396, "media_type": "tv", "name": "Breaking Bad", "first_air_date": "2008-01-20" },
                { "id": 500, "media_type": "person", "name": "Actor Person" }
            ]
        })),
    )
}

async fn mock_trending_movies(
    State(auth): State<MockAuthExpectation>,
    Path(window): Path<String>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    assert!(window == "day" || window == "week");
    (
        StatusCode::OK,
        rate_limit_headers(),
        Json(json!({
            "page": 1,
            "total_pages": 3,
            "total_results": 60,
            "results": [
                { "id": 603, "vote_average": 8.2 },
                { "id": 157336, "vote_average": 8.4 }
            ]
        })),
    )
}

async fn mock_trending_shows(
    State(auth): State<MockAuthExpectation>,
    Path(window): Path<String>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    assert!(window == "day" || window == "week");
    (
        StatusCode::OK,
        rate_limit_headers(),
        Json(json!({
            "page": 1,
            "total_pages": 2,
            "total_results": 40,
            "results": [
                { "id": 1396, "vote_average": 8.9 }
            ]
        })),
    )
}

async fn mock_popular_movies(
    State(auth): State<MockAuthExpectation>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    (
        StatusCode::OK,
        rate_limit_headers(),
        Json(json!({
            "page": 1,
            "total_pages": 1,
            "total_results": 1,
            "results": [
                { "id": 27205, "vote_average": 8.4 }
            ]
        })),
    )
}

async fn mock_popular_shows(
    State(auth): State<MockAuthExpectation>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, HeaderMap, Json<Value>) {
    if let Err(err) = verify_auth(&auth, &headers, &query) {
        return err;
    }
    (
        StatusCode::OK,
        rate_limit_headers(),
        Json(json!({
            "page": 1,
            "total_pages": 1,
            "total_results": 1,
            "results": [
                { "id": 60059, "vote_average": 8.7 }
            ]
        })),
    )
}

#[tokio::test]
async fn plugin_conformance_passes_against_mock_tmdb() {
    let secret_file =
        TempSecretFile::new("mock-tmdb-bearer-read-access-credential-for-loopback-test\n");
    let (api_base, handle) = spawn_mock_tmdb(MockAuthExpectation {
        expected_bearer: Some(
            "mock-tmdb-bearer-read-access-credential-for-loopback-test".to_owned(),
        ),
        expected_api_key: None,
    })
    .await;

    let config = TmdbConfig::default()
        .with_api_base(api_base)
        .with_api_key_file(&secret_file.file_uri())
        .expect("load TMDB secret from file://");

    assert_plugin_conformance(build_router(config))
        .await
        .expect("plugin conformance must pass");

    handle.abort();
}

#[tokio::test]
async fn metadata_episodes_search_catalogs_and_strict_anime_rejection() {
    let secret_file =
        TempSecretFile::new("mock-tmdb-bearer-read-access-credential-for-loopback-test");
    let (api_base, handle) = spawn_mock_tmdb(MockAuthExpectation {
        expected_bearer: Some(
            "mock-tmdb-bearer-read-access-credential-for-loopback-test".to_owned(),
        ),
        expected_api_key: None,
    })
    .await;

    let config = TmdbConfig::default()
        .with_api_base(api_base)
        .with_api_key_file(&secret_file.file_uri())
        .expect("load secret file");

    let router = build_router(config);
    let svc = ConnectRpcService::new(router);
    let base_uri: Uri = "http://localhost".parse().expect("valid synthetic URI");
    let client_cfg = ClientConfig::new(base_uri).with_protocol(Protocol::Connect);

    let plugin_client =
        PluginServiceClient::new(ServiceTransport::new(svc.clone()), client_cfg.clone());
    let meta_client =
        MetadataPluginServiceClient::new(ServiceTransport::new(svc.clone()), client_cfg.clone());
    let cat_client = CatalogPluginServiceClient::new(ServiceTransport::new(svc), client_cfg);

    // 1. Manifest verification
    let manifest = plugin_client
        .get_manifest(GetManifestRequest::default())
        .await
        .expect("get manifest")
        .into_view()
        .to_owned_message()
        .manifest
        .into_option()
        .expect("manifest present");
    assert_eq!(manifest.id, "metadata_tmdb");
    assert_eq!(manifest.license_spdx, "AGPL-3.0-or-later");
    assert_eq!(
        manifest.categories,
        vec![
            EnumValue::from(PluginCategory::PLUGIN_CATEGORY_METADATA),
            EnumValue::from(PluginCategory::PLUGIN_CATEGORY_CATALOG),
        ]
    );
    assert_eq!(
        manifest.supported_domains,
        vec![
            EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
            EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
        ]
    );

    // 2. Metadata capabilities
    let caps = meta_client
        .get_metadata_capabilities(GetMetadataCapabilitiesRequest::default())
        .await
        .expect("get capabilities")
        .into_view()
        .to_owned_message()
        .capabilities
        .into_option()
        .expect("capabilities present");
    assert_eq!(
        caps.supported_domains,
        vec![
            EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
            EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
        ]
    );
    assert_eq!(caps.supported_id_providers, vec!["tmdb", "imdb", "tvdb"]);
    assert!(caps.supports_episodes);
    assert!(caps.supports_artwork);
    assert!(caps.supports_search);

    // 3. Movie metadata (by TMDB ID)
    let movie = meta_client
        .get_media_metadata(GetMediaMetadataRequest {
            external_id: MessageField::some(ExternalId {
                provider: "tmdb".into(),
                domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
                value: "603".into(),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .expect("get movie metadata")
        .into_view()
        .to_owned_message()
        .metadata
        .into_option()
        .expect("movie metadata present");

    assert_eq!(
        movie.domain,
        EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE)
    );
    assert_eq!(
        movie.release_status,
        EnumValue::from(ReleaseStatus::RELEASE_STATUS_FINISHED)
    );
    assert_eq!(movie.release_year, Some(1999));
    assert_eq!(movie.runtime_seconds, Some(136 * 60));
    assert_eq!(movie.genres, vec!["Action", "Science Fiction"]);
    assert_eq!(
        movie.studios,
        vec!["Warner Bros. Pictures", "Village Roadshow Pictures"]
    );
    assert!(
        movie
            .titles
            .iter()
            .any(|t| t.language == "en" && t.value == "The Matrix")
    );
    assert!(
        movie
            .titles
            .iter()
            .any(|t| t.language == "es" && t.value == "Matrix")
    );
    assert!(
        movie
            .external_ids
            .iter()
            .any(|e| e.provider == "tmdb" && e.value == "603")
    );
    assert!(
        movie
            .external_ids
            .iter()
            .any(|e| e.provider == "imdb" && e.value == "tt0133093")
    );
    assert!(
        movie
            .external_ids
            .iter()
            .any(|e| e.provider == "tvdb" && e.value == "169")
    );
    assert!(movie.artwork.iter().any(|a| {
        a.kind == "poster"
            && a.url == "https://image.tmdb.org/t/p/original/f89U3ADr1oiB1s9GkdPOEpXUk5H.jpg"
    }));
    assert!(movie.artwork.iter().any(|a| a.kind == "backdrop"));

    // 3b. Movie lookup via IMDb external ID (/find/{imdb_id})
    let movie_by_imdb = meta_client
        .get_media_metadata(GetMediaMetadataRequest {
            external_id: MessageField::some(ExternalId {
                provider: "imdb".into(),
                domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
                value: "tt0133093".into(),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .expect("get movie by imdb")
        .into_view()
        .to_owned_message()
        .metadata
        .into_option()
        .expect("movie present");
    assert!(
        movie_by_imdb
            .external_ids
            .iter()
            .any(|e| e.provider == "tmdb" && e.value == "603")
    );

    // 4. TV Show metadata
    let show = meta_client
        .get_media_metadata(GetMediaMetadataRequest {
            external_id: MessageField::some(ExternalId {
                provider: "tmdb".into(),
                domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
                value: "1396".into(),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .expect("get show metadata")
        .into_view()
        .to_owned_message()
        .metadata
        .into_option()
        .expect("show metadata present");

    assert_eq!(show.domain, EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW));
    assert_eq!(show.release_year, Some(2008));
    assert_eq!(show.total_episodes, Some(62));
    assert_eq!(show.runtime_seconds, Some(45 * 60));
    assert_eq!(show.studios, vec!["AMC", "Sony Pictures Television"]);
    assert!(
        show.external_ids
            .iter()
            .any(|e| e.provider == "tvdb" && e.value == "81189")
    );
    assert!(
        show.external_ids
            .iter()
            .any(|e| e.provider == "imdb" && e.value == "tt0903747")
    );
    assert!(show.started_at.is_set());
    assert!(show.ended_at.is_set());

    // 5. BatchGetMediaMetadata
    let batch = meta_client
        .batch_get_media_metadata(BatchGetMediaMetadataRequest {
            external_ids: vec![
                ExternalId {
                    provider: "tmdb".into(),
                    domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
                    value: "603".into(),
                    ..Default::default()
                },
                ExternalId {
                    provider: "tmdb".into(),
                    domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
                    value: "1396".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        })
        .await
        .expect("batch get metadata")
        .into_view()
        .to_owned_message();
    assert_eq!(batch.items.len(), 2);

    // 6. GetEpisodesMetadata (specific season + all seasons)
    let season_one = meta_client
        .get_episodes_metadata(GetEpisodesMetadataRequest {
            external_id: MessageField::some(ExternalId {
                provider: "tmdb".into(),
                domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
                value: "1396".into(),
                ..Default::default()
            }),
            season_number: Some(1),
            ..Default::default()
        })
        .await
        .expect("get season 1 episodes")
        .into_view()
        .to_owned_message();
    assert_eq!(season_one.episodes.len(), 2);
    let ep1 = &season_one.episodes[0];
    let ep1_ref = ep1.episode_ref.as_option().expect("ep1 ref");
    assert_eq!(ep1_ref.season_number, Some(1));
    assert_eq!(ep1_ref.episode_number, 1);
    assert_eq!(
        ep1_ref.kind,
        EnumValue::from(EpisodeKind::EPISODE_KIND_REGULAR)
    );
    assert_eq!(ep1.runtime_seconds, Some(58 * 60));
    assert!(ep1.aired_at.is_set());
    assert!(ep1.artwork.iter().any(|a| a.kind == "still"));

    let all_seasons = meta_client
        .get_episodes_metadata(GetEpisodesMetadataRequest {
            external_id: MessageField::some(ExternalId {
                provider: "tmdb".into(),
                domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
                value: "1396".into(),
                ..Default::default()
            }),
            season_number: None,
            ..Default::default()
        })
        .await
        .expect("get all seasons")
        .into_view()
        .to_owned_message();
    assert_eq!(all_seasons.episodes.len(), 3);
    assert_eq!(
        all_seasons.episodes[0]
            .episode_ref
            .as_option()
            .expect("special ref")
            .kind,
        EnumValue::from(EpisodeKind::EPISODE_KIND_SPECIAL)
    );

    // 7. SearchMediaMetadata (movie, show, and multi)
    let movie_search = meta_client
        .search_media_metadata(SearchMediaMetadataRequest {
            domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
            query: "Matrix".into(),
            release_year: Some(1999),
            page: MessageField::some(PageRequest {
                page_size: 20,
                page_token: "1".into(),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .expect("search movie")
        .into_view()
        .to_owned_message();
    assert_eq!(movie_search.items.len(), 1);
    let movie_page = movie_search.page.into_option().expect("page meta");
    assert_eq!(movie_page.next_page_token, "2");
    assert_eq!(movie_page.total_size, Some(25));

    let show_search = meta_client
        .search_media_metadata(SearchMediaMetadataRequest {
            domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
            query: "Breaking Bad".into(),
            ..Default::default()
        })
        .await
        .expect("search show")
        .into_view()
        .to_owned_message();
    assert_eq!(show_search.items.len(), 1);
    assert_eq!(
        show_search.items[0].domain,
        EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW)
    );

    let multi_search = meta_client
        .search_media_metadata(SearchMediaMetadataRequest {
            domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_UNSPECIFIED),
            query: "Breaking".into(),
            ..Default::default()
        })
        .await
        .expect("search multi")
        .into_view()
        .to_owned_message();
    // Person result must be filtered out; movie + tv remain.
    assert_eq!(multi_search.items.len(), 2);

    // 8. CatalogPluginService: ListCatalogDefinitions + FetchCatalog (all 4 catalogs)
    let defs = cat_client
        .list_catalog_definitions(ListCatalogDefinitionsRequest::default())
        .await
        .expect("list catalogs")
        .into_view()
        .to_owned_message();
    let ids: Vec<&str> = defs
        .catalogs
        .iter()
        .map(|c| c.catalog_id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            CATALOG_TRENDING_MOVIES,
            CATALOG_TRENDING_SHOWS,
            CATALOG_POPULAR_MOVIES,
            CATALOG_POPULAR_SHOWS,
        ]
    );

    for (catalog_id, expected_domain) in [
        (CATALOG_TRENDING_MOVIES, MediaDomain::MEDIA_DOMAIN_MOVIE),
        (CATALOG_TRENDING_SHOWS, MediaDomain::MEDIA_DOMAIN_SHOW),
        (CATALOG_POPULAR_MOVIES, MediaDomain::MEDIA_DOMAIN_MOVIE),
        (CATALOG_POPULAR_SHOWS, MediaDomain::MEDIA_DOMAIN_SHOW),
    ] {
        let mut filters = HashMap::new();
        if catalog_id.contains("trending") {
            filters.insert("time_window".to_owned(), "day".to_owned());
        }
        let fetched = cat_client
            .fetch_catalog(FetchCatalogRequest {
                catalog_id: catalog_id.into(),
                filters: filters.into_iter().collect(),
                ..Default::default()
            })
            .await
            .expect("fetch catalog")
            .into_view()
            .to_owned_message();
        assert!(!fetched.entries.is_empty());
        assert_eq!(
            fetched.entries[0]
                .external_id
                .as_option()
                .expect("catalog ext id")
                .domain,
            EnumValue::from(expected_domain)
        );
    }

    // 9. Strict MEDIA_DOMAIN_ANIME rejection across EVERY metadata RPC
    let anime_ext = ExternalId {
        provider: "tmdb".into(),
        domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_ANIME),
        value: "1396".into(),
        ..Default::default()
    };

    let err_get = meta_client
        .get_media_metadata(GetMediaMetadataRequest {
            external_id: MessageField::some(anime_ext.clone()),
            ..Default::default()
        })
        .await
        .expect_err("must reject anime GetMediaMetadata");
    assert_eq!(err_get.code, ErrorCode::InvalidArgument);

    let err_batch = meta_client
        .batch_get_media_metadata(BatchGetMediaMetadataRequest {
            external_ids: vec![anime_ext.clone()],
            ..Default::default()
        })
        .await
        .expect_err("must reject anime BatchGetMediaMetadata");
    assert_eq!(err_batch.code, ErrorCode::InvalidArgument);

    let err_eps = meta_client
        .get_episodes_metadata(GetEpisodesMetadataRequest {
            external_id: MessageField::some(anime_ext),
            ..Default::default()
        })
        .await
        .expect_err("must reject anime GetEpisodesMetadata");
    assert_eq!(err_eps.code, ErrorCode::InvalidArgument);

    let err_search = meta_client
        .search_media_metadata(SearchMediaMetadataRequest {
            domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_ANIME),
            query: "Frieren".into(),
            ..Default::default()
        })
        .await
        .expect_err("must reject anime SearchMediaMetadata");
    assert_eq!(err_search.code, ErrorCode::InvalidArgument);

    // 10. Live rate-limit header tracking
    let limits = plugin_client
        .get_rate_limit_status(GetRateLimitStatusRequest::default())
        .await
        .expect("rate limit status")
        .into_view()
        .to_owned_message();
    assert_eq!(limits.buckets.len(), 1);
    assert_eq!(limits.buckets[0].limit, 40);
    assert_eq!(limits.buckets[0].remaining, 37);

    handle.abort();
}

#[tokio::test]
async fn api_key_query_param_auth_mode_works_via_file_secret() {
    let secret_file = TempSecretFile::new("mock-v3-api-key-short\n");
    let (api_base, handle) = spawn_mock_tmdb(MockAuthExpectation {
        expected_bearer: None,
        expected_api_key: Some("mock-v3-api-key-short".to_owned()),
    })
    .await;

    let config = TmdbConfig::default()
        .with_api_base(api_base)
        .with_auth_mode(TmdbAuthMode::Auto)
        .with_api_key_file(&secret_file.file_uri())
        .expect("load short v3 api key from file://");

    let router = build_router(config);
    let svc = ConnectRpcService::new(router);
    let base_uri: Uri = "http://localhost".parse().expect("valid synthetic URI");
    let client_cfg = ClientConfig::new(base_uri).with_protocol(Protocol::Connect);
    let meta_client = MetadataPluginServiceClient::new(ServiceTransport::new(svc), client_cfg);

    let movie = meta_client
        .get_media_metadata(GetMediaMetadataRequest {
            external_id: MessageField::some(ExternalId {
                provider: "tmdb".into(),
                domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
                value: "603".into(),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .expect("fetch movie via ?api_key auth")
        .into_view()
        .to_owned_message()
        .metadata
        .into_option()
        .expect("movie present");
    assert_eq!(movie.release_year, Some(1999));

    handle.abort();
}
