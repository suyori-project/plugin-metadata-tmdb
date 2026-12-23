//! Integration tests for `suyori-plugin-metadata-tmdb` against a loopback mock TMDB REST server.

use std::collections::HashMap;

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

#[path = "integration/details.rs"]
mod details;
#[path = "integration/discover.rs"]
mod discover;
#[path = "integration/lists.rs"]
mod lists;
#[path = "integration/records.rs"]
mod records;

use lists::*;
use records::*;

struct TempSecretFile(tempfile::NamedTempFile);

impl TempSecretFile {
    fn new(contents: &str) -> Self {
        let file = tempfile::NamedTempFile::new().expect("temporary credential");
        std::fs::write(file.path(), contents).expect("write test credential");
        Self(file)
    }

    fn file_uri(&self) -> String {
        format!("file://{}", self.0.path().display())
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

async fn clients() -> (ConnectRpcService, ClientConfig, tokio::task::JoinHandle<()>) {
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

    (svc, client_cfg, handle)
}

#[tokio::test]
async fn capabilities() {
    let (svc, client_cfg, handle) = clients().await;
    let plugin_client =
        PluginServiceClient::new(ServiceTransport::new(svc.clone()), client_cfg.clone());
    let meta_client =
        MetadataPluginServiceClient::new(ServiceTransport::new(svc.clone()), client_cfg.clone());
    // Manifest verification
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
            EnumValue::from(PluginCategory::PLUGIN_CATEGORY_RECOMMENDATION),
        ]
    );
    assert_eq!(
        manifest.supported_domains,
        vec![
            EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
            EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
        ]
    );

    // Metadata capabilities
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
    assert_eq!(caps.native_id_provider, "tmdb");
    assert!(caps.supports_episodes);
    assert!(caps.supports_artwork);
    assert!(caps.supports_search);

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
