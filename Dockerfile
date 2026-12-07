# syntax=docker/dockerfile:1.7

FROM node:24-bookworm-slim AS frontend
WORKDIR /build
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY frontend/ ./
RUN npm run build

FROM rust:1.100-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY migrations ./migrations
RUN cargo build --release --locked

FROM debian:bookworm-slim AS runtime

RUN mkdir -p /data/media && chown 10001:10001 /data/media

WORKDIR /app

COPY --from=builder /app/target/release/prefill-keep /usr/local/bin/prefill-keep
COPY --from=builder /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=frontend /public/editor.js /app/public/editor.js
COPY --chown=10001:10001 public/app.css public/favicon.svg /app/public/

USER 10001:10001

ENV HOST=0.0.0.0 \
    PORT=3000 \
    MEDIA_DIR=/data/media \
    RUST_LOG=prefill_keep=info,sqlx=warn

EXPOSE 3000

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=5 \
    CMD ["/usr/local/bin/prefill-keep", "--healthcheck"]

ENTRYPOINT ["/usr/local/bin/prefill-keep"]
