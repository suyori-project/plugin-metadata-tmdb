//! Catalog and seed-based recommendations.

use std::collections::HashMap;

use super::{
    CATALOG_POPULAR_MOVIES, CATALOG_POPULAR_SHOWS, CATALOG_TRENDING_MOVIES, CATALOG_TRENDING_SHOWS,
    Cursor, TmdbMetadataPlugin, map_tmdb_error, require_show_or_movie_domain, tmdb,
};
use suyori_contracts::buffa::{EnumValue, MessageField};
use suyori_contracts::connectrpc::{
    ConnectError, Encodable, RequestContext, Response, ServiceRequest, ServiceResult,
};
use suyori_contracts::suyori::common::v1::MediaDomain;
use suyori_contracts::suyori::plugin::v1::{
    CatalogDescriptor, CatalogPluginService, FetchCatalogRequest, FetchCatalogResponse,
    GetRecommendationCapabilitiesRequest, GetRecommendationCapabilitiesResponse,
    GetRecommendationsRequest, GetRecommendationsResponse, ListCatalogDefinitionsRequest,
    ListCatalogDefinitionsResponse, RecommendationCapabilities, RecommendationPluginService,
};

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
        let cursor = Cursor::parse(req.page.as_option())?;
        let filters: HashMap<String, String> = req.filters.into_iter().collect();

        let ctx = self.request_context()?;
        let (entries, page_meta) =
            tmdb::fetch_catalog(&ctx, &req.catalog_id, &filters, cursor.page)
                .await
                .map_err(map_tmdb_error)?;

        let (entries, page) = cursor.apply(entries, page_meta)?;
        Ok(Response::new(FetchCatalogResponse {
            entries,
            page: MessageField::some(page),
            ..Default::default()
        }))
    }
}

impl RecommendationPluginService for TmdbMetadataPlugin {
    async fn get_recommendation_capabilities<'a>(
        &'a self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, GetRecommendationCapabilitiesRequest>,
    ) -> ServiceResult<impl Encodable<GetRecommendationCapabilitiesResponse> + Send + use<'a>> {
        Ok(Response::new(GetRecommendationCapabilitiesResponse {
            capabilities: MessageField::some(RecommendationCapabilities {
                supported_domains: vec![
                    MediaDomain::MEDIA_DOMAIN_SHOW.into(),
                    MediaDomain::MEDIA_DOMAIN_MOVIE.into(),
                ],
                supports_seed_media: true,
                supports_profile_history: false,
                supported_seed_id_providers: vec![tmdb::TMDB_PROVIDER.to_owned()],
                ..Default::default()
            }),
            ..Default::default()
        }))
    }

    async fn get_recommendations<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, GetRecommendationsRequest>,
    ) -> ServiceResult<impl Encodable<GetRecommendationsResponse> + Send + use<'a>> {
        let req = request.to_owned_message();
        let domain = require_show_or_movie_domain(req.domain)?;
        let [seed] = req.seeds.as_slice() else {
            return Err(ConnectError::invalid_argument(
                "TMDB recommendations require exactly one seed",
            ));
        };
        let seed = seed
            .external_id
            .as_option()
            .ok_or_else(|| ConnectError::invalid_argument("seed external_id is required"))?;
        let cursor = Cursor::parse(req.page.as_option())?;
        let ctx = self.request_context()?;
        let (entries, meta) = tmdb::recommendations(&ctx, domain, seed, cursor.page)
            .await
            .map_err(map_tmdb_error)?;
        let (recommendations, page) = cursor.apply(entries, meta)?;
        Ok(Response::new(GetRecommendationsResponse {
            recommendations,
            page: MessageField::some(page),
            ..Default::default()
        }))
    }
}
