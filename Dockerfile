FROM rust:1-slim-bookworm AS builder
RUN apt-get update && apt-get install -y --no-install-recommends cmake && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
ARG CARGO_BUILD_JOBS=3
RUN cargo build --release --locked --bin suyori-plugin-metadata-tmdb

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=builder /src/target/release/suyori-plugin-metadata-tmdb /usr/local/bin/suyori-plugin-metadata-tmdb
USER 65532:65532
EXPOSE 8081
ENTRYPOINT ["/usr/local/bin/suyori-plugin-metadata-tmdb"]
