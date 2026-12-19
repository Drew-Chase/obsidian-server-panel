# syntax=docker/dockerfile:1

ARG RUST_VERSION=1.97

FROM rust:${RUST_VERSION}-bookworm AS build
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,target=/cargo-target,sharing=locked \
    CARGO_TARGET_DIR=/cargo-target cargo build --release --locked -p obsidian-host \
    && cp /cargo-target/release/obsidian-host /usr/local/bin/obsidian-host

FROM debian:bookworm-slim AS runtime
LABEL org.opencontainers.image.source="https://github.com/Drew-Chase/obsidian-server-panel" \
      org.opencontainers.image.description="Obsidian hosting agent" \
      org.opencontainers.image.licenses="GPL-3.0-or-later"
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates tini \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /etc/obsidian-host /var/lib/obsidian-host
COPY --from=build /usr/local/bin/obsidian-host /usr/local/bin/obsidian-host
COPY crates/obsidian-host/tiers.toml /etc/obsidian-host/tiers.toml
VOLUME ["/var/lib/obsidian-host"]
ENTRYPOINT ["tini", "--", "obsidian-host"]
CMD ["serve"]
