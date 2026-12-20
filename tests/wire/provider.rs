//! Provider examples plus explicit edge cases and response fault injection.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU16, AtomicUsize, Ordering},
    },
};

use axum::{
    Json, Router,
    extract::{OriginalUri, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, task::JoinHandle};

#[derive(Clone)]
pub struct Provider {
    pub base: String,
    examples: Arc<Value>,
    fault: Arc<AtomicU16>,
    requests: Arc<AtomicUsize>,
}

impl Provider {
    pub async fn start() -> (Self, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("upstream socket");
        let base = format!(
            "http://{}/3",
            listener.local_addr().expect("upstream address")
        );
        let examples: Value = serde_json::from_str(include_str!("../fixtures/tmdb-v3.json"))
            .expect("published response examples");
        let provider = Self {
            base,
            examples: Arc::new(examples),
            fault: Arc::default(),
            requests: Arc::default(),
        };
        let app = Router::new().fallback(route).with_state(provider.clone());
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("test server");
        });
        (provider, task)
    }

    pub fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
    pub fn fault(&self, code: u16) {
        self.fault.store(code, Ordering::SeqCst);
    }
}

async fn route(
    State(source): State<Provider>,
    uri: OriginalUri,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    source.requests.fetch_add(1, Ordering::SeqCst);
    let param = |k: &str| params.get(k).map(String::as_str).unwrap_or_default();
    if param("api_key") != "fixture-only" {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match source.fault.load(Ordering::SeqCst) {
        429 => return (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "2")]).into_response(),
        503 => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        401 => return StatusCode::UNAUTHORIZED.into_response(),
        302 => return (StatusCode::FOUND, [("location", "/3/configuration")]).into_response(),
        200 => return "invalid JSON".into_response(),
        _ => {}
    }
    let examples = &source.examples;
    let multi = &examples["search/multi"];
    let result = match uri.path() {
        "/3/configuration" => examples["configuration"].clone(),
        "/3/search/multi"
            if param("page") == "1"
                && param("year").is_empty()
                && param("include_adult") == "false" =>
        {
            let mut mixed = multi.clone();
            mixed["results"]
                .as_array_mut()
                .expect("published results")
                .extend([
                    json!({"id":44,"media_type":"person"}),
                    json!({"id":45,"media_type":"movie","release_date":null}),
                ]);
            mixed
        }
        "/3/search/multi" if param("page") == "2" || param("page") == "500" => {
            json!({"page":param("page").parse::<u32>().expect("number"),"total_pages":800,
                "results":[multi["results"][1],multi["results"][3]]})
        }
        "/3/search/movie" if param("year") == "1977" => json!({"page":1,"total_pages":1,"results":[
            multi["results"][0],multi["results"][2],
            {"id":12,"release_date":"1977-04-08","original_language":"ja","genre_ids":[18]},
            {"id":13,"release_date":"1977-04-08","origin_country":["JP"],"genre_ids":[16]}
        ]}),
        "/3/search/tv" if param("first_air_date_year") == "2021" => multi.clone(),
        "/3/tv/1399" => examples["tv/{series_id}"].clone(),
        "/3/tv/1399/season/1" if param("language") == "de-DE" => {
            examples["tv/{series_id}/season/{season_number}"].clone()
        }
        "/3/tv/1399/season/8" if param("language") == "de-DE" => {
            // Project the provider's season 8 and finale into its season endpoint shape.
            let show = &examples["tv/{series_id}"];
            let mut season = show["seasons"][1].clone();
            season["episodes"] = json!([show["last_episode_to_air"]]);
            season
        }
        "/3/tv/40000" => json!({
            "id":40000,"status":"Returning Series","seasons":[{"season_number":2}],
            "next_episode_to_air":{"show_id":40000,"season_number":2,
                "episode_number":1,"air_date":"2036-02-29"}
        }),
        "/3/tv/40000/season/2" => json!({
            "season_number":2,"episodes":[
                {"id":101,"season_number":2,"episode_number":1,"air_date":"2036-02-29","still_path":null},
                {"id":102,"season_number":2,"episode_number":2,"air_date":null,"still_path":"/preview.jpg"},
                {"id":103,"season_number":2,"episode_number":3,"air_date":"","still_path":" "},
                {"id":104,"season_number":2,"episode_number":4},
                {"id":105,"season_number":2,"episode_number":5,"air_date":"2037-02-29"}
            ]
        }),
        "/3/tv/40001" => json!({"id":40001,"backdrop_path":null,
            "next_episode_to_air":{"episode_number":2,"air_date":null}}),
        "/3/tv/40002" => json!({"id":40002,"backdrop_path":"",
            "next_episode_to_air":{"air_date":"2037-03-01"}}),
        "/3/tv/40003" => json!({"id":40003,
            "next_episode_to_air":{"episode_number":0,"air_date":"2037-03-01-extra"}}),
        "/3/tv/40004" => json!({"id":40004,
            "next_episode_to_air":{"show_id":40000,"episode_number":1,"air_date":"2036-02-29"}}),
        "/3/tv/40005" => json!({"id":40005,"seasons":[{"season_number":2}]}),
        "/3/tv/40005/season/2" => json!({"season_number":2,"episodes":[
            {"id":101,"show_id":40000,"season_number":2,"episode_number":1,"air_date":"2036-02-29"}
        ]}),
        "/3/movie/11" => examples["movie/{movie_id}"].clone(),
        "/3/tv/114478" => {
            json!({"id":114478, "original_language":"ja", "genres":[{"id":16,"name":"Animación"}]})
        }
        "/3/movie/782054" => {
            json!({"id":782054, "keywords":{"keywords":[{"id":210024,"name":"anime"}]}})
        }
        "/3/movie/1" => return StatusCode::GONE.into_response(),
        "/3/trending/tv/week" => examples["trending/tv/{time_window}"].clone(),
        "/3/trending/movie/day" if param("language") == "es-ES" => {
            examples["trending/movie/{time_window}"].clone()
        }
        "/3/movie/popular" if param("region") == "FR" => multi.clone(),
        "/3/tv/popular" => multi.clone(),
        "/3/tv/1399/recommendations" => {
            let mut response = examples["tv/{series_id}/recommendations"].clone();
            response["results"]
                .as_array_mut()
                .expect("TV recommendations")
                .extend([multi["results"][3].clone(), multi["results"][0].clone()]);
            response
        }
        "/3/movie/11/recommendations" => examples["trending/movie/{time_window}"].clone(),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    Json(result).into_response()
}
