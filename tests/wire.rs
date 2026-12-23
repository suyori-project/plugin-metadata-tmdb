//! Connect JSON over TCP with a separately launched plugin and a provider fixture server.

#[path = "wire/airing.rs"]
mod airing;
#[path = "wire/host.rs"]
mod host;
#[path = "wire/provider.rs"]
mod provider;

use host::Host;
use provider::Provider;
use serde_json::{Value, json};
use std::time::Duration;

const SHOW: &str = "MEDIA_DOMAIN_SHOW";
const MOVIE: &str = "MEDIA_DOMAIN_MOVIE";
const HEALTHY: &str = "HEALTH_STATE_HEALTHY";
const SEARCH: &str = "MetadataPluginService/SearchMediaMetadata";
const DETAIL: &str = "MetadataPluginService/GetMediaMetadata";
const EPISODES: &str = "MetadataPluginService/GetEpisodesMetadata";
const RECOMMEND: &str = "RecommendationPluginService/GetRecommendations";

fn id(domain: &str, n: u64) -> Value {
    json!({"domain":domain,"provider":"tmdb","value":n.to_string()})
}

fn ids(result: &Value, key: &str) -> Vec<String> {
    result[key]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            let external = entry.get("externalId").unwrap_or(&entry["externalIds"][0]);
            assert_eq!(external["provider"], "tmdb");
            external["value"].as_str().expect("external ID").to_owned()
        })
        .collect()
}

async fn search(host: &Host) {
    let movies = host
        .rpc(
            SEARCH,
            json!({"domain":MOVIE,"query":"film","releaseYear":1977}),
        )
        .await;
    assert_eq!(ids(&movies, "items"), ["11", "12"]);
    let shows = host
        .rpc(
            SEARCH,
            json!({"domain":SHOW,"query":"tv","releaseYear":2021}),
        )
        .await;
    assert_eq!(ids(&shows, "items"), ["105971"]);
    for (year, expected) in [
        (1977, "11"),
        (2022, "83867"),
        (2021, "105971"),
        (2008, "4194"),
    ] {
        let r = host
            .rpc(SEARCH, json!({"query":"star","releaseYear":year}))
            .await;
        assert_eq!(ids(&r, "items"), [expected]);
        assert!(r["page"]["totalSize"].is_null());
    }
    let page = host
        .rpc(SEARCH, json!({"query":"star","page":{"pageSize":2}}))
        .await;
    assert_eq!(ids(&page, "items"), ["11", "83867"]);
    assert_eq!(page["page"]["nextPageToken"], "1:2");
    let next = host
        .rpc(
            SEARCH,
            json!({"query":"star","page":{"pageToken":page["page"]["nextPageToken"]}}),
        )
        .await;
    assert_eq!(ids(&next, "items"), ["4194", "105971", "45"]);
    assert_eq!(next["page"]["nextPageToken"], "2");
    let empty = host
        .rpc(SEARCH, json!({"query":"star","page":{"pageToken":"2"}}))
        .await;
    assert!(ids(&empty, "items").is_empty());
    assert_eq!(empty["page"]["nextPageToken"], "3");
    let last = host
        .rpc(SEARCH, json!({"query":"star","page":{"pageToken":"500"}}))
        .await;
    assert!(last["page"]["nextPageToken"].is_null());
    for token in ["0", "501", "2:z", "-3", "1:99"] {
        host.error(
            SEARCH,
            json!({"query":"star","page":{"pageToken":token}}),
            "invalid_argument",
        )
        .await;
    }
}

async fn discovery(host: &Host) {
    let catalogs = host
        .rpc("CatalogPluginService/ListCatalogDefinitions", json!({}))
        .await;
    assert_eq!(catalogs["catalogs"].as_array().expect("catalogs").len(), 4);
    for (catalog, filters, expect) in [
        ("tmdb_trending_shows", json!({}), vec!["103768"]),
        (
            "tmdb_trending_movies",
            json!({"time_window":"day","language":"es-ES"}),
            vec!["934433", "502356"],
        ),
        ("tmdb_popular_movies", json!({"region":"FR"}), vec!["11"]),
        (
            "tmdb_popular_shows",
            json!({}),
            vec!["83867", "4194", "105971"],
        ),
    ] {
        let r = host
            .rpc(
                "CatalogPluginService/FetchCatalog",
                json!({"catalogId":catalog,"filters":filters}),
            )
            .await;
        assert_eq!(ids(&r, "entries"), expect);
        assert_eq!(r["page"]["nextPageToken"], "2");
    }
    let caps = host
        .rpc(
            "RecommendationPluginService/GetRecommendationCapabilities",
            json!({}),
        )
        .await;
    assert_eq!(caps["capabilities"]["supportsSeedMedia"], true);
    assert_eq!(
        caps["capabilities"]["supportedSeedIdProviders"],
        json!(["tmdb"])
    );
    for (domain, n, expected) in [
        (SHOW, 1399, ["1396", "1402"]),
        (MOVIE, 11, ["934433", "502356"]),
    ] {
        let r = host
            .rpc(
                RECOMMEND,
                json!({"domain":domain,"seeds":[{"externalId":id(domain,n)}]}),
            )
            .await;
        assert_eq!(ids(&r, "recommendations"), expected);
        assert_eq!(r["page"]["nextPageToken"], "2");
    }
    host.error(
        RECOMMEND,
        json!({"domain":SHOW,"seeds":[{"externalId":id(MOVIE,11)}]}),
        "invalid_argument",
    )
    .await;
    host.error(
        RECOMMEND,
        json!({"domain":SHOW,"seeds":[]}),
        "invalid_argument",
    )
    .await;
    host.error(
        RECOMMEND,
        json!({"domain":SHOW,"seeds":[{"externalId":id(SHOW,114478)}]}),
        "not_found",
    )
    .await;
}

async fn detail_and_deletions(host: &Host) {
    let r = host
        .rpc(
            "MetadataPluginService/BatchGetMediaMetadata",
            json!({"externalIds":[
                id(MOVIE,11),id(SHOW,114478),id(MOVIE,782054),id(MOVIE,1),id(SHOW,1399)
            ]}),
        )
        .await;
    assert_eq!(ids(&r, "items"), ["11", "1399"]);
    assert_eq!(r["items"][0]["titles"][0]["value"], "Star Wars");
    assert_eq!(r["items"][1]["totalEpisodes"], 73);
    let r = host
        .rpc(
            EPISODES,
            json!({"externalId":id(SHOW,1399),"preferredLanguages":["de-DE"]}),
        )
        .await;
    assert_eq!(r["episodes"][0]["runtimeSeconds"], 3720);
    assert_eq!(
        r["episodes"][0]["episodeRef"]["externalIds"][0]["value"],
        "63056"
    );
    assert_eq!(
        r["episodes"][0]["episodeRef"]["externalIds"][0]["globallyUniqueEpisodeId"],
        true
    );
    assert_eq!(r["episodes"][1]["episodeRef"]["episodeNumber"], 2);
    for seed in [
        id(MOVIE, 1),
        id(MOVIE, 782054),
        id(SHOW, 114478),
        id(SHOW, 999),
    ] {
        host.error(DETAIL, json!({"externalId":seed}), "not_found")
            .await;
    }
    host.error(
        EPISODES,
        json!({"externalId":id(SHOW,114478),"seasonNumber":1}),
        "not_found",
    )
    .await;
}

async fn recovery(host: &Host, provider: &Provider) {
    for (response, code) in [
        (200, "unavailable"),
        (503, "unavailable"),
        (302, "unavailable"),
        (401, "unauthenticated"),
    ] {
        provider.fault(response);
        host.error(SEARCH, json!({"query":"film"}), code).await;
        host.health("HEALTH_STATE_UNHEALTHY").await;
    }
    provider.fault(429);
    host.error(SEARCH, json!({"query":"film"}), "resource_exhausted")
        .await;
    let count = provider.requests();
    provider.fault(0);
    let limits = host
        .rpc("PluginService/GetRateLimitStatus", json!({}))
        .await;
    assert_eq!(limits["buckets"][0]["bucketName"], "tmdb_api");
    assert!(limits["buckets"][0]["resetAt"].is_string());
    host.health("HEALTH_STATE_DEGRADED").await;
    host.error(
        DETAIL,
        json!({"externalId":id(MOVIE,11)}),
        "resource_exhausted",
    )
    .await;
    assert_eq!(
        count,
        provider.requests(),
        "requests must respect Retry-After"
    );
    tokio::time::sleep(Duration::from_millis(2050)).await;
    host.health(HEALTHY).await;
    let limits = host
        .rpc("PluginService/GetRateLimitStatus", json!({}))
        .await;
    assert!(limits["buckets"].is_null());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn standalone_wire_protocol_outage_and_restart() {
    let (provider, task) = Provider::start().await;
    let host = Host::start(&provider.base).await;
    host.health(HEALTHY).await;
    let manifest = host.rpc("PluginService/GetManifest", json!({})).await;
    assert_eq!(manifest["manifest"]["id"], "metadata_tmdb");
    assert_eq!(
        manifest["manifest"]["categories"]
            .as_array()
            .expect("categories")
            .len(),
        3
    );
    let validation = host.rpc("PluginService/ValidateConfig", json!({})).await;
    assert_eq!(validation["valid"], true);
    let caps = host
        .rpc("MetadataPluginService/GetMetadataCapabilities", json!({}))
        .await;
    assert_eq!(
        caps["capabilities"]["supportedDomains"],
        json!([SHOW, MOVIE])
    );
    assert_eq!(caps["capabilities"]["nativeIdProvider"], "tmdb");
    let calls = provider.requests();
    host.error(
        DETAIL,
        json!({"externalId":{"provider":"imdb","domain":MOVIE,"value":"../configuration"}}),
        "invalid_argument",
    )
    .await;
    host.error(
        "MetadataPluginService/BatchGetMediaMetadata",
        json!({"externalIds":vec![id(MOVIE,11);21]}),
        "invalid_argument",
    )
    .await;
    assert_eq!(
        provider.requests(),
        calls,
        "invalid IDs and batches must fail before reaching the provider"
    );
    search(&host).await;
    discovery(&host).await;
    detail_and_deletions(&host).await;
    airing::published_examples(&host).await;
    airing::scheduled_and_tba(&host).await;
    recovery(&host, &provider).await;
    drop(host);
    let restarted = Host::start(&provider.base).await;
    restarted.health(HEALTHY).await;
    discovery(&restarted).await;
    airing::published_examples(&restarted).await;
    airing::scheduled_and_tba(&restarted).await;
    drop(restarted);
    task.abort();
}
