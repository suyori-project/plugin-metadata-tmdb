# Suyori TMDB metadata and discovery

This [Suyori](https://github.com/suyori-project) plugin provides movie and TV show metadata, episodes, discovery catalogs, and recommendations using [TMDB API v3](https://developer.themoviedb.org/). It is licensed under `AGPL-3.0-or-later`.

Pre-alpha. The tests use [provider-published examples](tests/fixtures/) and a controlled HTTP server. They do not require a TMDB account. See [issue #1](https://github.com/suyori-project/plugin-metadata-tmdb/issues/1) for integration status.

## Configuration

Mount your [TMDB credential](https://developer.themoviedb.org/docs/authentication-application) as a read-only file. Set `TMDB_API_KEY_FILE` to its absolute file URI, such as `file:///run/secrets/tmdb`. The standalone service refuses to start without a credential.

| Optional variable | Default | Purpose |
| --- | --- | --- |
| `SUYORI_LISTEN_ADDR` | `0.0.0.0:8081` | Listen address for ConnectRPC and `/healthz` |
| `TMDB_AUTH_MODE` | `auto` | Select `bearer` for a read access token or `api_key` for a v3 key |
| `TMDB_LANGUAGE` | `en-US` | Default language for upstream requests |
| `TMDB_TIMEOUT_MS` | `10000` | Timeout per request in milliseconds |
| `TMDB_API_BASE` | `https://api.themoviedb.org/3` | API base |
| `TMDB_IMAGE_BASE` | `https://image.tmdb.org/t/p/original` | Artwork base |

## Discovery

Use `tmdb_trending_movies`, `tmdb_trending_shows`, `tmdb_popular_movies`, or `tmdb_popular_shows` for a catalog. Recommendations take one seed with a matching Movie or Show domain. The plugin sends the seed's resolved TMDB ID to the provider. It does not send profile history.

Anime requests are rejected. The plugin filters animated records with Japanese original language or Japanese origin, and excludes detail records tagged as anime. Missing or incorrect provider tags can affect classification. [Multi-search](https://developer.themoviedb.org/reference/search-multi) uses the movie release date or first TV air date to check the requested year. Continue with the returned page token even if a page contains no matching items.

During a [provider rate limit](https://developer.themoviedb.org/docs/rate-limiting), `GetRateLimitStatus` reports the reset time when available. The plugin honors both seconds and HTTP dates in `Retry-After`.

## Artwork and air dates

Movie and show metadata include `backdrop_url` when TMDB supplies a backdrop. Episodes expose `still_url` for their own image. The same URLs remain in the artwork list. Relative paths use the configured image base.

Show details report the upcoming episode number within its season and its air date independently. An announced number can appear before a date is available. TMDB calendar dates map to midnight UTC, including scheduled future episodes. Missing or invalid dates leave the timestamp unset.

## Verification

Run `cargo test --workspace --locked` to exercise the compiled service over loopback. To run the same test against a local Linux container, use rootless Podman with host networking.

```sh
podman build -t localhost/tmdb-test .
TMDB_TEST_IMAGE=localhost/tmdb-test cargo test --locked --test wire
```

For Docker on Linux, build with `docker build` and set `TMDB_TEST_ENGINE=docker` alongside `TMDB_TEST_IMAGE`. The test launches the release image twice against a local provider fixture and checks metadata, discovery, failure recovery and restart behavior.

## Credits

This product uses the TMDB API but is not endorsed or certified by TMDB.

See [TMDB attribution requirements](https://developer.themoviedb.org/docs/faq), [Suyori wire contracts](https://github.com/suyori-project/contracts), and [contribution guidelines](https://github.com/suyori-project/.github/blob/main/CONTRIBUTING.md).
