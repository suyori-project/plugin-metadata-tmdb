use super::*;

#[tokio::test]
async fn metadata_and_episodes() {
    let (svc, client_cfg, handle) = clients().await;
    let meta_client = MetadataPluginServiceClient::new(ServiceTransport::new(svc), client_cfg);
    // Movie metadata (by TMDB ID)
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

    // Movie lookup via IMDb external ID (/find/{imdb_id})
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

    // TV Show metadata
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

    // BatchGetMediaMetadata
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

    // GetEpisodesMetadata (specific season + all seasons)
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
    assert_eq!(ep1_ref.episode_number, Some(1));
    assert!(
        ep1_ref
            .external_ids
            .iter()
            .any(|e| e.provider == "tmdb" && e.globally_unique_episode_id)
    );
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

    handle.abort();
}
