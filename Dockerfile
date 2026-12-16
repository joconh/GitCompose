# Stage 1: dashboard
FROM node:26-alpine AS frontend-builder
WORKDIR /app
COPY frontend/package*.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

# Stage 2: agent. libgit2 and OpenSSL are built in (vendored).
FROM rust:1-slim-trixie AS backend-builder
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential cmake perl pkg-config \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY backend/ ./
RUN cargo build --release --locked -p git-compose-server

# Stage 3: runtime
FROM debian:trixie-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    unzip \
    docker-cli \
    openssh-client \
    && rm -rf /var/lib/apt/lists/*

# Bitwarden CLI. The GPL build is enough: the agent only reads items.
# To update: pick a release on https://github.com/bitwarden/clients/releases and
# take the sha256 of bw-oss-linux-<version>.zip from the release assets.
ARG BW_VERSION=2026.11.1
ARG BW_SHA256=242d77fa741230cbc2f4972eecfc709c73e431cb46adfbd6dade1f367e5a5262
RUN curl -fL "https://github.com/bitwarden/clients/releases/download/cli-v${BW_VERSION}/bw-oss-linux-${BW_VERSION}.zip" -o bw.zip \
    && echo "${BW_SHA256}  bw.zip" | sha256sum -c - \
    && unzip bw.zip \
    && mv bw /usr/local/bin/ \
    && chmod +x /usr/local/bin/bw \
    && rm bw.zip

# Docker Compose plugin, verified by checksum like the Bitwarden CLI.
# To update: pick a release on https://github.com/docker/compose/releases and
# take the sha256 of docker-compose-linux-x86_64 from its checksums.txt.
ARG COMPOSE_VERSION=v2.24.6
ARG COMPOSE_SHA256=eca30ae32dc451f9e6d6c8ddce078a76f23b355c3ca0ab391d58f59e87c0d310
RUN mkdir -p /usr/libexec/docker/cli-plugins \
    && curl -fSL "https://github.com/docker/compose/releases/download/${COMPOSE_VERSION}/docker-compose-linux-x86_64" -o /usr/libexec/docker/cli-plugins/docker-compose \
    && echo "${COMPOSE_SHA256}  /usr/libexec/docker/cli-plugins/docker-compose" | sha256sum -c - \
    && chmod +x /usr/libexec/docker/cli-plugins/docker-compose

# The data volume may be owned by another user.
RUN printf '[safe]\n\tdirectory = *\n' > /root/.gitconfig

WORKDIR /app
COPY --from=backend-builder /app/target/release/git-compose-server /usr/local/bin/
COPY --from=frontend-builder /app/dist ./static

EXPOSE 8000
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${PORT:-8000}/api/v1/health" || exit 1
CMD ["git-compose-server"]
