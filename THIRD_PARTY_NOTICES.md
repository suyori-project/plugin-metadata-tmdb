# Third-Party Notices

`suyori-project/plugin-metadata-tmdb` is licensed under `AGPL-3.0-or-later`.

Key direct dependencies (audited via `deny.toml` and `cargo-deny` in CI):
- `suyori-contracts`, `suyori-plugin-sdk` (`MIT OR Apache-2.0`) — Generated Suyori v1 ConnectRPC contracts and plugin runtime SDK
- `reqwest`, `url`, `httpdate` (`MIT OR Apache-2.0`) — Async HTTP/TLS client (using `rustls`) and URL handling
- `tokio`, `tracing`, `tracing-subscriber` (`MIT`) — Async runtime and structured logging
- `serde`, `serde_json`, `time`, `thiserror` (`MIT OR Apache-2.0`) — Serialization, calendar/timestamp conversions, and error types
- `tempfile` (`MIT OR Apache-2.0`, dev-dependency) — Isolated credential files for tests
- `axum` (`MIT`), `http` (`MIT OR Apache-2.0`, dev-dependencies) — Loopback mock TMDB REST server used in integration tests
