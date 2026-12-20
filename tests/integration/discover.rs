use super::*;

#[tokio::test]
async fn search_catalogs_domain_guards_and_quota() {
    let (svc, client_cfg, handle) = clients().await;
    let plugin_client =
        PluginServiceClient::new(ServiceTransport::new(svc.clone()), client_cfg.clone());
    let meta_client =
        MetadataPluginServiceClient::new(ServiceTransport::new(svc.clone()), client_cfg.clone());
    let cat_client = CatalogPluginServiceClient::new(ServiceTransport::new(svc), client_cfg);

    // SearchMediaMetadata (movie, show, and multi)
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

    // CatalogPluginService: ListCatalogDefinitions + FetchCatalog (all 4 catalogs)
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

    // Strict MEDIA_DOMAIN_ANIME rejection across EVERY metadata RPC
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

    // Live rate-limit header tracking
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
