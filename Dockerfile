# syntax=docker/dockerfile:1

# ---- builder ----
FROM rust:1.89-slim-bookworm AS builder
WORKDIR /app

RUN apt-get update \
    && apt-get install -y --no-install-recommends pkg-config \
    && rm -rf /var/lib/apt/lists/*

COPY . .
# Build with the LLM advisor available; it still degrades to the heuristic at
# runtime when no API key is configured.
RUN cargo build --release -p walletlens-node --features llm

# ---- runtime ----
FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -r -u 10001 walletlens

WORKDIR /app
COPY --from=builder /app/target/release/walletlens-node /usr/local/bin/walletlens-node

USER walletlens
ENV WALLETLENS_HOST=0.0.0.0 \
    WALLETLENS_PORT=8080 \
    WALLETLENS_LOG_JSON=true \
    RUST_LOG=info

EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/walletlens-node"]
# Default to the GraphQL intelligence server; override with e.g.
# `docker run … analyze --advisor llm`.
CMD ["serve"]
