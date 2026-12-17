//! ConnectRPC `PluginLifecycle`, `MetadataPluginService`, and `CatalogPluginService`
//! implementations for TMDB (non-anime Shows and Movies).

use std::collections::HashMap;
use std::sync::Arc;

use suyori_contracts::CONTRACT_VERSION;
use suyori_contracts::buffa::{EnumValue, MessageField};
use suyori_contracts::buffa_types::google::protobuf::Struct;
use suyori_contracts::connectrpc::{
    ConnectError, Encodable, RequestContext, Response, ServiceRequest, ServiceResult,
};
use suyori_contracts::suyori::common::v1::{MediaDomain, PageRequest, PageResponse};
use suyori_contracts::suyori::plugin::v1::{
    BatchGetMediaMetadataRequest, BatchGetMediaMetadataResponse, CatalogDescriptor,
    CatalogPluginService, FetchCatalogRequest, FetchCatalogResponse, GetEpisodesMetadataRequest,
    GetEpisodesMetadataResponse, GetMediaMetadataRequest, GetMediaMetadataResponse,
    GetMetadataCapabilitiesRequest, GetMetadataCapabilitiesResponse, ListCatalogDefinitionsRequest,
    ListCatalogDefinitionsResponse, MetadataCapabilities, MetadataPluginService, PluginCategory,
    PluginManifest, RateLimitBucket, SearchMediaMetadataRequest, SearchMediaMetadataResponse,
};
use suyori_plugin_sdk::{ConfigValidation, HealthReport, ManifestBuilder, PluginLifecycle};
use tokio::sync::RwLock;

use crate::config::{TmdbConfig, validate_declarative_config};
use crate::tmdb::{
    self, IMDB_PROVIDER, MAX_BATCH_SIZE, RateLimitSnapshot, TMDB_PROVIDER, TVDB_PROVIDER,
    TmdbError, TmdbRequestContext,
};

/// Plugin manifest identifier registered with Suyori Core.
pub const PLUGIN_ID: &str = "metadata_tmdb";
/// Human-readable display name.
pub const PLUGIN_NAME: &str = "TMDB Metadata & Catalogs";
/// SPDX license identifier matching the repository `LICENSE`.
pub const PLUGIN_LICENSE_SPDX: &str = "AGPL-3.0-or-later";

/// Catalog ID for trending non-anime movies on TMDB.
pub const CATALOG_TRENDING_MOVIES: &str = "tmdb_trending_movies";
/// Catalog ID for trending non-anime TV shows on TMDB.
pub const CATALOG_TRENDING_SHOWS: &str = "tmdb_trending_shows";
/// Catalog ID for popular non-anime movies on TMDB.
pub const CATALOG_POPULAR_MOVIES: &str = "tmdb_popular_movies";
/// Catalog ID for popular non-anime TV shows on TMDB.
pub const CATALOG_POPULAR_SHOWS: &str = "tmdb_popular_shows";

/// Suyori Metadata and Catalog plugin backed by TMDB REST API v3.
#[derive(Clone)]
pub struct TmdbMetadataPlugin {
    inner: Arc<TmdbMetadataInner>,
}

struct TmdbMetadataInner {
    manifest: PluginManifest,
    config: TmdbConfig,
    http: Result<reqwest::Client, String>,
    rate_limit: RwLock<Option<RateLimitSnapshot>>,
}

impl TmdbMetadataPlugin {
    /// Construct a new [`TmdbMetadataPlugin`] from declarative configuration.
    pub fn new(config: TmdbConfig) -> Self {
        let manifest = build_manifest(&config);
        let http = reqwest::Client::builder()
            .timeout(config.request_timeout)
            .user_agent(format!(
                "suyori-plugin-metadata-tmdb/{}",
                env!("CARGO_PKG_VERSION")
            ))
            .build()
            .map_err(|err| format!("failed to construct HTTP client: {err}"));

        Self {
            inner: Arc::new(TmdbMetadataInner {
                manifest,
                config,
                http,
                rate_limit: RwLock::new(None),
            }),
        }
    }

    fn request_context(&self) -> Result<TmdbRequestContext<'_>, ConnectError> {
        let client = self
            .inner
            .http
            .as_ref()
            .map_err(|msg| ConnectError::internal(msg.clone()))?;
        Ok(TmdbRequestContext {
            client,
            config: &self.inner.config,
            rate_limit: &self.inner.rate_limit,
        })
    }
}

impl PluginLifecycle for TmdbMetadataPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.inner.manifest
    }

    async fn health_check(&self) -> HealthReport {
        let Ok(ctx) = self.request_context() else {
            return HealthReport::unhealthy("HTTP client initialization failed");
        };

        match tmdb::health_ping(&ctx).await {
            Ok(()) => HealthReport::healthy("TMDB REST API reachable")
                .with_detail("api_base", self.inner.config.api_base.clone()),
            Err(TmdbError::RateLimited(msg)) => HealthReport::degraded(msg),
            Err(TmdbError::Unauthorized(msg)) => HealthReport::unhealthy(msg),
            Err(err) => HealthReport::unhealthy(format!("TMDB API unreachable: {err}")),
        }
    }

    async fn validate_config(&self, config: Option<&Struct>) -> ConfigValidation {
        validate_declarative_config(&self.inner.config, config)
    }

    async fn rate_limits(&self) -> Vec<RateLimitBucket> {
        let guard = self.inner.rate_limit.read().await;
        match guard.as_ref() {
            Some(snapshot) => vec![snapshot.to_proto()],
            None => Vec::new(),
        }
    }
}

impl MetadataPluginService for TmdbMetadataPlugin {
    async fn get_metadata_capabilities<'a>(
        &'a self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, GetMetadataCapabilitiesRequest>,
    ) -> ServiceResult<impl Encodable<GetMetadataCapabilitiesResponse> + Send + use<'a>> {
        let capabilities = MetadataCapabilities {
            supported_domains: vec![
                EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
                EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
            ],
            supported_id_providers: vec![
                TMDB_PROVIDER.to_owned(),
                IMDB_PROVIDER.to_owned(),
                TVDB_PROVIDER.to_owned(),
            ],
            supports_episodes: true,
            supports_relations: false,
            supports_artwork: true,
            supports_search: true,
            max_batch_size: MAX_BATCH_SIZE,
            ..Default::default()
        };

        Ok(Response::new(GetMetadataCapabilitiesResponse {
            capabilities: MessageField::some(capabilities),
            ..Default::default()
        }))
    }

    async fn get_media_metadata<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, GetMediaMetadataRequest>,
    ) -> ServiceResult<impl Encodable<GetMediaMetadataResponse> + Send + use<'a>> {
        let req = request.to_owned_message();
        let ext_id = req
            .external_id
            .into_option()
            .ok_or_else(|| ConnectError::invalid_argument("external_id is required"))?;
        let domain = require_show_or_movie_domain(ext_id.domain)?;

        let ctx = self.request_context()?;
        let metadata = tmdb::fetch_media_metadata(&ctx, domain, &ext_id, &req.preferred_languages)
            .await
            .map_err(map_tmdb_error)?;

        Ok(Response::new(GetMediaMetadataResponse {
            metadata: MessageField::some(metadata),
            ..Default::default()
        }))
    }

    async fn batch_get_media_metadata<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, BatchGetMediaMetadataRequest>,
    ) -> ServiceResult<impl Encodable<BatchGetMediaMetadataResponse> + Send + use<'a>> {
        let req = request.to_owned_message();
        let max_items = usize::try_from(MAX_BATCH_SIZE).unwrap_or(20);
        if req.external_ids.len() > max_items {
            return Err(ConnectError::invalid_argument(format!(
                "batch size {} exceeds max_batch_size {MAX_BATCH_SIZE}",
                req.external_ids.len()
            )));
        }

        let mut validated = Vec::with_capacity(req.external_ids.len());
        for ext in &req.external_ids {
            let domain = require_show_or_movie_domain(ext.domain)?;
            validated.push((domain, ext));
        }

        let ctx = self.request_context()?;
        let mut items = Vec::with_capacity(validated.len());
        for (domain, ext) in validated {
            match tmdb::fetch_media_metadata(&ctx, domain, ext, &req.preferred_languages).await {
                Ok(meta) => items.push(meta),
                Err(TmdbError::NotFound(_)) => continue,
                Err(err) => return Err(map_tmdb_error(err)),
            }
        }

        Ok(Response::new(BatchGetMediaMetadataResponse {
            items,
            ..Default::default()
        }))
    }

    async fn get_episodes_metadata<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, GetEpisodesMetadataRequest>,
    ) -> ServiceResult<impl Encodable<GetEpisodesMetadataResponse> + Send + use<'a>> {
        let req = request.to_owned_message();
        let ext_id = req
            .external_id
            .into_option()
            .ok_or_else(|| ConnectError::invalid_argument("external_id is required"))?;
        require_show_domain(ext_id.domain)?;

        let ctx = self.request_context()?;
        let episodes = tmdb::fetch_episodes_metadata(
            &ctx,
            &ext_id,
            req.season_number,
            &req.preferred_languages,
        )
        .await
        .map_err(map_tmdb_error)?;

        Ok(Response::new(GetEpisodesMetadataResponse {
            episodes,
            ..Default::default()
        }))
    }

    async fn search_media_metadata<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, SearchMediaMetadataRequest>,
    ) -> ServiceResult<impl Encodable<SearchMediaMetadataResponse> + Send + use<'a>> {
        let req = request.to_owned_message();
        let domain = validate_search_domain(req.domain)?;
        let page_num = parse_tmdb_page(req.page.as_option())?;

        let ctx = self.request_context()?;
        let (items, page_meta) =
            tmdb::search_media(&ctx, domain, &req.query, req.release_year, page_num)
                .await
                .map_err(map_tmdb_error)?;

        Ok(Response::new(SearchMediaMetadataResponse {
            items,
            page: MessageField::some(PageResponse {
                next_page_token: page_meta.next_page_token,
                total_size: page_meta.total_size,
                ..Default::default()
            }),
            ..Default::default()
        }))
    }
}

impl CatalogPluginService for TmdbMetadataPlugin {
    async fn list_catalog_definitions<'a>(
        &'a self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, ListCatalogDefinitionsRequest>,
    ) -> ServiceResult<impl Encodable<ListCatalogDefinitionsResponse> + Send + use<'a>> {
        let catalogs = vec![
            CatalogDescriptor {
                catalog_id: CATALOG_TRENDING_MOVIES.to_owned(),
                title: "Trending Movies".to_owned(),
                domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
                filter_keys: vec!["time_window".to_owned(), "language".to_owned()],
                recommended_ttl_seconds: 1800,
                ..Default::default()
            },
            CatalogDescriptor {
                catalog_id: CATALOG_TRENDING_SHOWS.to_owned(),
                title: "Trending Shows".to_owned(),
                domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
                filter_keys: vec!["time_window".to_owned(), "language".to_owned()],
                recommended_ttl_seconds: 1800,
                ..Default::default()
            },
            CatalogDescriptor {
                catalog_id: CATALOG_POPULAR_MOVIES.to_owned(),
                title: "Popular Movies".to_owned(),
                domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
                filter_keys: vec!["region".to_owned(), "language".to_owned()],
                recommended_ttl_seconds: 3600,
                ..Default::default()
            },
            CatalogDescriptor {
                catalog_id: CATALOG_POPULAR_SHOWS.to_owned(),
                title: "Popular Shows".to_owned(),
                domain: EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
                filter_keys: vec!["language".to_owned()],
                recommended_ttl_seconds: 3600,
                ..Default::default()
            },
        ];

        Ok(Response::new(ListCatalogDefinitionsResponse {
            catalogs,
            ..Default::default()
        }))
    }

    async fn fetch_catalog<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, FetchCatalogRequest>,
    ) -> ServiceResult<impl Encodable<FetchCatalogResponse> + Send + use<'a>> {
        let req = request.to_owned_message();
        let page_num = parse_tmdb_page(req.page.as_option())?;
        let filters: HashMap<String, String> = req.filters.into_iter().collect();

        let ctx = self.request_context()?;
        let (entries, page_meta) = tmdb::fetch_catalog(&ctx, &req.catalog_id, &filters, page_num)
            .await
            .map_err(map_tmdb_error)?;

        Ok(Response::new(FetchCatalogResponse {
            entries,
            page: MessageField::some(PageResponse {
                next_page_token: page_meta.next_page_token,
                total_size: page_meta.total_size,
                ..Default::default()
            }),
            ..Default::default()
        }))
    }
}

fn build_manifest(config: &TmdbConfig) -> PluginManifest {
    let mut builder = ManifestBuilder::new(
        PLUGIN_ID,
        PLUGIN_NAME,
        env!("CARGO_PKG_VERSION"),
        PLUGIN_LICENSE_SPDX,
    )
    .category(PluginCategory::PLUGIN_CATEGORY_METADATA)
    .category(PluginCategory::PLUGIN_CATEGORY_CATALOG)
    .domain(MediaDomain::MEDIA_DOMAIN_SHOW)
    .domain(MediaDomain::MEDIA_DOMAIN_MOVIE)
    .supports_batching(true);

    for host in config.egress_hosts_hint() {
        builder = builder.egress_host(host);
    }

    builder.build().unwrap_or_else(|_| PluginManifest {
        id: PLUGIN_ID.to_owned(),
        name: PLUGIN_NAME.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        contract_version: CONTRACT_VERSION.to_owned(),
        license_spdx: PLUGIN_LICENSE_SPDX.to_owned(),
        categories: vec![
            EnumValue::from(PluginCategory::PLUGIN_CATEGORY_METADATA),
            EnumValue::from(PluginCategory::PLUGIN_CATEGORY_CATALOG),
        ],
        supported_domains: vec![
            EnumValue::from(MediaDomain::MEDIA_DOMAIN_SHOW),
            EnumValue::from(MediaDomain::MEDIA_DOMAIN_MOVIE),
        ],
        supports_batching: true,
        ..Default::default()
    })
}

fn require_show_or_movie_domain(
    domain: EnumValue<MediaDomain>,
) -> Result<MediaDomain, ConnectError> {
    match domain {
        EnumValue::Known(MediaDomain::MEDIA_DOMAIN_SHOW) => Ok(MediaDomain::MEDIA_DOMAIN_SHOW),
        EnumValue::Known(MediaDomain::MEDIA_DOMAIN_MOVIE) => Ok(MediaDomain::MEDIA_DOMAIN_MOVIE),
        EnumValue::Known(MediaDomain::MEDIA_DOMAIN_ANIME) => Err(ConnectError::invalid_argument(
            "metadata_tmdb strictly rejects MEDIA_DOMAIN_ANIME; only MEDIA_DOMAIN_SHOW and MEDIA_DOMAIN_MOVIE are supported",
        )),
        _ => Err(ConnectError::invalid_argument(
            "metadata_tmdb requires domain MEDIA_DOMAIN_SHOW or MEDIA_DOMAIN_MOVIE",
        )),
    }
}

fn require_show_domain(domain: EnumValue<MediaDomain>) -> Result<(), ConnectError> {
    match domain {
        EnumValue::Known(MediaDomain::MEDIA_DOMAIN_SHOW) => Ok(()),
        EnumValue::Known(MediaDomain::MEDIA_DOMAIN_ANIME) => Err(ConnectError::invalid_argument(
            "metadata_tmdb strictly rejects MEDIA_DOMAIN_ANIME; only MEDIA_DOMAIN_SHOW supports episodes",
        )),
        EnumValue::Known(MediaDomain::MEDIA_DOMAIN_MOVIE) => Err(ConnectError::invalid_argument(
            "MEDIA_DOMAIN_MOVIE does not support episodic metadata",
        )),
        _ => Err(ConnectError::invalid_argument(
            "GetEpisodesMetadata requires MEDIA_DOMAIN_SHOW",
        )),
    }
}

fn validate_search_domain(domain: EnumValue<MediaDomain>) -> Result<MediaDomain, ConnectError> {
    match domain {
        EnumValue::Known(MediaDomain::MEDIA_DOMAIN_SHOW) => Ok(MediaDomain::MEDIA_DOMAIN_SHOW),
        EnumValue::Known(MediaDomain::MEDIA_DOMAIN_MOVIE) => Ok(MediaDomain::MEDIA_DOMAIN_MOVIE),
        EnumValue::Known(MediaDomain::MEDIA_DOMAIN_UNSPECIFIED) => {
            Ok(MediaDomain::MEDIA_DOMAIN_UNSPECIFIED)
        }
        EnumValue::Known(MediaDomain::MEDIA_DOMAIN_ANIME) => Err(ConnectError::invalid_argument(
            "metadata_tmdb strictly rejects MEDIA_DOMAIN_ANIME; only MEDIA_DOMAIN_SHOW and MEDIA_DOMAIN_MOVIE are supported",
        )),
        EnumValue::Unknown(_) => Err(ConnectError::invalid_argument("unknown media domain")),
    }
}

fn parse_tmdb_page(page: Option<&PageRequest>) -> Result<u32, ConnectError> {
    let Some(req) = page else {
        return Ok(1);
    };
    if req.page_token.trim().is_empty() {
        return Ok(1);
    }
    let parsed: u32 = req.page_token.trim().parse().map_err(|_| {
        ConnectError::invalid_argument(format!("invalid page_token `{}`", req.page_token))
    })?;
    Ok(parsed.max(1))
}

fn map_tmdb_error(err: TmdbError) -> ConnectError {
    match err {
        TmdbError::InvalidArgument(msg) => ConnectError::invalid_argument(msg),
        TmdbError::NotFound(msg) => ConnectError::not_found(msg),
        TmdbError::Unauthorized(msg) => ConnectError::unauthenticated(msg),
        TmdbError::RateLimited(msg) => ConnectError::resource_exhausted(msg),
        TmdbError::Upstream(msg) => ConnectError::unavailable(msg),
    }
}
