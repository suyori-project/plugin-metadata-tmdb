# TMDB v3 response examples

[tmdb-v3.json](tmdb-v3.json) contains field projections from TMDB's [published OpenAPI responses](https://developer.themoviedb.org/openapi/tmdb-api.json), retrieved on 2026-12-20. The input SHA-256 was `1c709375fe994e58c5a35aba7c9abfa7f28aa7103ed6c2052ea5ab0b62af081b`.

Each key identifies a path after `/3/`. Values come from the first JSON example for a successful GET. Lists retain their original pagination metadata and the following zero-based result indices.

| Path | Indices |
| --- | --- |
| `search/multi` | 0 through 5 |
| `trending/tv/{time_window}` | 0, 5, 16 |
| `trending/movie/{time_window}` | 0, 2 |
| `tv/{series_id}/recommendations` | 0, 1 |

The series projection includes season 1 and the season projection includes episodes 1 and 2. Configuration retains the secure image base. Unused fields, including synopses, were removed.

These are provider-published examples. The tests also construct explicit boundary cases in Rust. Credentialed live requests are outside this fixture suite.
