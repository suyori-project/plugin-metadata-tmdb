# Repository Instructions (`plugin-metadata-tmdb`)

## Scope
Official Suyori metadata and catalog plugin (`AGPL-3.0-or-later`) implementing `suyori.plugin.v1.PluginService`, `MetadataPluginService`, and `CatalogPluginService` over ConnectRPC for non-anime Shows and Movies using TMDB.

## Architectural Rules
- Keep this plugin a thin protocol mediator translating TMDB REST endpoints into Suyori v1 contracts; metadata precedence, SmartViews, and canonical identity merging remain in `suyori-core`.
- Enforce strict 3-domain separation: accept only `MEDIA_DOMAIN_SHOW` and `MEDIA_DOMAIN_MOVIE`, and explicitly reject `MEDIA_DOMAIN_ANIME`.
- Enforce `#![forbid(unsafe_code)]`, `#![warn(missing_docs)]`, and zero `.unwrap()` / `.expect()` in production library and binary code.
- Load TMDB credentials strictly from `file://` secret files (`suyori_plugin_sdk::read_secret_file`) wrapped in `SecretString`; never log secret values.
- Use `reqwest` with `rustls-tls` and `time`; avoid OpenSSL and banned crates (`serde_yml`, `chrono`).
- Expose both `pub fn build_router(config: TmdbConfig) -> Router` in `src/lib.rs` and a standalone binary in `src/main.rs`.

## Validation
Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --locked`, and `cargo-deny check`, and sign commits (`git commit -S`).
