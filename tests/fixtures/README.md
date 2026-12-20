# TMDB v3 response examples

[tmdb-v3.json](tmdb-v3.json) contains field projections from TMDB's [published OpenAPI responses](https://developer.themoviedb.org/openapi/tmdb-api.json), retrieved on 2026-12-20. The input SHA-256 was `1c709375fe994e58c5a35aba7c9abfa7f28aa7103ed6c2052ea5ab0b62af081b`.

Each key identifies a path after `/3/`. Values come from the first JSON example for a successful GET. Lists retain their original pagination metadata and the following zero-based result indices.

| Path | Indices |
| --- | --- |
| `search/multi` | 0 through 5 |
| `trending/tv/{time_window}` | 0, 5, 16 |
| `trending/movie/{time_window}` | 0, 2 |
| `tv/{series_id}/recommendations` | 0, 1 |

The movie and series projections retain poster and backdrop paths. Multi-search retains backdrop paths. The series projection contains season summaries for seasons 1 and 8, the finale in `last_episode_to_air`, and a null `next_episode_to_air`. The published season 1 example supplies episodes 1 and 2 with their still paths and air dates. Configuration retains the secure image base. Unused fields, including synopses, were removed.

The [test provider](../wire/provider.rs) assembles the season 8 endpoint from the published season summary and finale, using the same response shape as season 1. Show IDs 40000 through 40005 are synthetic cases for scheduled or unannounced episodes, malformed dates, missing artwork, and mismatched series IDs. The tests use no live TMDB credentials.
