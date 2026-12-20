//! Artwork and schedule checks through the public plugin wire format.
use super::*;

fn assert_art(item: &Value, field: &str, kind: &str, file: &str) {
    let expected = format!("https://image.tmdb.org/t/p/original/{file}");
    assert_eq!(item[field], expected);
    let artwork = item["artwork"].as_array().expect("artwork collection");
    let mut matches = artwork.iter().filter(|image| image["kind"] == kind);
    let image = matches.next().expect("artwork kind");
    assert_eq!(image["url"], expected);
    assert_eq!(image["sourcePluginId"], "metadata_tmdb");
    assert!(matches.next().is_none(), "duplicate artwork");
}

fn no_schedule(item: &Value) {
    assert!(item.get("nextAiringEpisode").is_none());
    assert!(item.get("nextAiringAt").is_none());
}

pub(super) async fn published_examples(host: &Host) {
    let batch = host
        .rpc(
            "MetadataPluginService/BatchGetMediaMetadata",
            json!({"externalIds":[id(MOVIE,11),id(SHOW,1399)]}),
        )
        .await;
    let film = &batch["items"][0];
    assert_eq!(film["domain"], MOVIE);
    assert_art(
        film,
        "backdropUrl",
        "backdrop",
        "2w4xG178RpB4MDAIfTkqAuSJzec.jpg",
    );
    no_schedule(film);
    let show = &batch["items"][1];
    assert_eq!(show["domain"], SHOW);
    assert_art(
        show,
        "backdropUrl",
        "backdrop",
        "6LWy0jvMpmjoS9fojNgHIKoWL05.jpg",
    );
    no_schedule(show);

    let search = host
        .rpc(SEARCH, json!({"query":"star","page":{"pageSize":2}}))
        .await;
    for (item, file) in [
        (&search["items"][0], "aDYSnJAK0BTVeE8osOy22Kz3SXY.jpg"),
        (&search["items"][1], "ajztm40qDPqMONaSJhQ2PaNe2Xd.jpg"),
    ] {
        assert_art(item, "backdropUrl", "backdrop", file);
        no_schedule(item);
    }

    let response = host
        .rpc(
            EPISODES,
            json!({"externalId":id(SHOW,1399),"preferredLanguages":["de-DE"]}),
        )
        .await;
    let episodes = response["episodes"].as_array().expect("two seasons");
    assert_eq!(episodes.len(), 3);
    for (ep, (season, number, day, file)) in episodes.iter().zip([
        (1, 1, "2011-04-17", "9hGF3WUkBf7cSjMg0cdMDHJkByd.jpg"),
        (1, 2, "2011-04-24", "l0GJx3IR8YasbztTJi5uK0XqkEo.jpg"),
        (8, 6, "2019-05-19", "zBi2O5EJfgTS6Ae0HdAYLm9o2nf.jpg"),
    ]) {
        assert_eq!(ep["episodeRef"]["seasonNumber"], season);
        assert_eq!(ep["episodeRef"]["episodeNumber"], number);
        assert_eq!(ep["airedAt"], format!("{day}T00:00:00Z"));
        assert_art(ep, "stillUrl", "still", file);
        assert!(ep.get("isFiller").is_none() && ep.get("isRecap").is_none());
    }
    let scoped = host
        .rpc(
            EPISODES,
            json!({"externalId":id(SHOW,1399),"preferredLanguages":["de-DE"],"seasonNumber":8}),
        )
        .await;
    assert_eq!(scoped["episodes"], json!([episodes[2]]));
}

pub(super) async fn scheduled_and_tba(host: &Host) {
    let upcoming = host.rpc(DETAIL, json!({"externalId":id(SHOW,40000)})).await;
    assert_eq!(upcoming["metadata"]["nextAiringEpisode"], 1);
    assert_eq!(upcoming["metadata"]["nextAiringAt"], "2036-02-29T00:00:00Z");
    assert!(upcoming["metadata"].get("backdropUrl").is_none());

    let response = host
        .rpc(EPISODES, json!({"externalId":id(SHOW,40000)}))
        .await;
    let episodes = response["episodes"].as_array().expect("upcoming episodes");
    assert_eq!(episodes.len(), 5);
    assert_eq!(episodes[0]["airedAt"], upcoming["metadata"]["nextAiringAt"]);
    assert!(episodes[0].get("stillUrl").is_none());
    assert_art(&episodes[1], "stillUrl", "still", "preview.jpg");
    for ep in &episodes[1..] {
        assert!(ep.get("airedAt").is_none());
    }
    for ep in &episodes[2..] {
        assert!(ep.get("stillUrl").is_none() && ep.get("artwork").is_none());
    }

    let batch = host
        .rpc(
            "MetadataPluginService/BatchGetMediaMetadata",
            json!({"externalIds":[id(SHOW,40001),id(SHOW,40002),id(SHOW,40003),id(SHOW,40004)]}),
        )
        .await;
    let items = batch["items"].as_array().expect("scheduling variants");
    assert_eq!(items.len(), 4);
    assert_eq!(items[0]["nextAiringEpisode"], 2);
    assert!(items[0].get("nextAiringAt").is_none());
    assert!(items[1].get("nextAiringEpisode").is_none());
    assert_eq!(items[1]["nextAiringAt"], "2037-03-01T00:00:00Z");
    no_schedule(&items[2]);
    no_schedule(&items[3]);
    for item in items {
        assert!(item.get("backdropUrl").is_none());
    }
    host.error(
        EPISODES,
        json!({"externalId":id(SHOW,40005)}),
        "unavailable",
    )
    .await;
}
