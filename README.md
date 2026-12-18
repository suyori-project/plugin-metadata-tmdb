# Suyori TMDB Metadata & Catalog Plugin

> **Status:** Pre-alpha plugin — paused pending Milestone 1. Verified against loopback mocks only; anime filtering in search/catalogs, `release_year` on multi-search, and `Retry-After` rate-limit parsing are tracked for post-Milestone 1. See [issue #1](https://github.com/suyori-project/plugin-metadata-tmdb/issues/1) and the [Suyori Roadmap](https://github.com/orgs/suyori-project/projects/1).

Official The Movie Database (TMDB) metadata and discovery catalog plugin for [Suyori](https://github.com/suyori-project), licensed under `AGPL-3.0-or-later`.

`suyori-plugin-metadata-tmdb` translates TMDB REST API v3 responses into Suyori's `MetadataPluginService` and `CatalogPluginService` ConnectRPC contracts strictly for the non-anime `Show` and `Movie` domains.

## Capabilities

- **Non-Anime Movie & Show Metadata**: Fetches localized titles, synopses, release dates, runtimes, genres, keywords, production companies and broadcast networks, poster and backdrop artwork URLs, and cross-provider external IDs (`tmdb`, `imdb`, `tvdb`).
- **Season & Episode Metadata**: Fetches episodic air dates, runtimes, titles, synopses, and still imagery from TMDB `/tv/{id}/season/{season_number}` (supporting both specific seasons and full series season enumeration).
- **Discovery Catalogs**: Exposes `tmdb_trending_movies`, `tmdb_trending_shows`, `tmdb_popular_movies`, and `tmdb_popular_shows`.
- **Strict Domain Separation**: Explicitly rejects `MEDIA_DOMAIN_ANIME` requests; anime metadata is handled exclusively by dedicated anime metadata plugins.

## Configuration

| Environment Variable | Required | Description |
| --- | --- | --- |
| `SUYORI_LISTEN_ADDR` | No | Listen address (default `0.0.0.0:8081`) |
| `TMDB_API_BASE` | No | TMDB REST API base URL (default `https://api.themoviedb.org/3`) |
| `TMDB_IMAGE_BASE` | No | Base URL prefix for TMDB poster/backdrop/still paths (default `https://image.tmdb.org/t/p/original`) |
| `TMDB_API_KEY_FILE` | Yes (production) | `file://` path to a TMDB v4 Read Access Token (Bearer) or v3 API key |
| `TMDB_AUTH_MODE` | No | Authentication mode: `auto` (default), `bearer`, or `api_key` |
| `TMDB_LANGUAGE` | No | Default BCP-47 language code for upstream requests (default `en-US`) |
| `TMDB_TIMEOUT_MS` | No | Outbound HTTP request timeout in milliseconds (default `10000`) |

## Documentation & Contracts

- Operator setup and deployment guides: [`suyori-project/docs`](https://github.com/suyori-project/docs)
- Wire contracts (`MetadataPluginService`, `CatalogPluginService`): [`suyori-project/contracts`](https://github.com/suyori-project/contracts)

## Building and Testing

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```
