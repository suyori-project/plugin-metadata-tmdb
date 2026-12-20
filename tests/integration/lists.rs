use super::*;

pub(super) async fn mock_search_movie(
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

pub(super) async fn mock_search_tv(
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

pub(super) async fn mock_search_multi(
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

pub(super) async fn mock_trending_movies(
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

pub(super) async fn mock_trending_shows(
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

pub(super) async fn mock_popular_movies(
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

pub(super) async fn mock_popular_shows(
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
