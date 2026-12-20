use super::*;

pub(super) async fn mock_configuration(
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

pub(super) async fn mock_movie_details(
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

pub(super) async fn mock_tv_details(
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

pub(super) async fn mock_tv_season(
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

pub(super) async fn mock_find(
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
