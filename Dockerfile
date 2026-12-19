# Stage 1: dashboard
# The dashboard is plain files, so it is built once for every architecture.
FROM --platform=$BUILDPLATFORM node:26-alpine AS frontend-builder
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

# `upgrade` picks up security fixes published after the base image was built.
RUN apt-get update && apt-get upgrade -y && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    unzip \
    docker-cli \
    openssh-client \
    && rm -rf /var/lib/apt/lists/*

# Bitwarden CLI. The GPL build is enough: the agent only reads items.
# To update: pick a release on https://github.com/bitwarden/clients/releases and
# take the sha256 of bw-oss-linux-<version>.zip and bw-oss-linux-arm64-<version>.zip
# (download them and run sha256sum).
ARG TARGETARCH
ARG BW_VERSION=2026.11.1
ARG BW_SHA256_AMD64=242d77fa741230cbc2f4972eecfc709c73e431cb46adfbd6dade1f367e5a5262
ARG BW_SHA256_ARM64=02682ca2198ebe10072e33e27964bf33a964c53910657a568ebcf419c3800f3f
RUN case "${TARGETARCH}" in \
      amd64) asset="bw-oss-linux-${BW_VERSION}.zip"; sum="${BW_SHA256_AMD64}" ;; \
      arm64) asset="bw-oss-linux-arm64-${BW_VERSION}.zip"; sum="${BW_SHA256_ARM64}" ;; \
      *) echo "unsupported architecture: ${TARGETARCH}" >&2; exit 1 ;; \
    esac \
    && curl -fL "https://github.com/bitwarden/clients/releases/download/cli-v${BW_VERSION}/${asset}" -o bw.zip \
    && echo "${sum}  bw.zip" | sha256sum -c - \
    && unzip bw.zip \
    && mv bw /usr/local/bin/ \
    && chmod +x /usr/local/bin/bw \
    && rm bw.zip

# Docker Compose plugin, verified by checksum like the Bitwarden CLI.
# To update: pick a release on https://github.com/docker/compose/releases and
# take the sha256 of docker-compose-linux-x86_64 and -aarch64 from its checksums.txt.
ARG COMPOSE_VERSION=v5.8.1
ARG COMPOSE_SHA256_AMD64=cf2713394ca63900da5d00e0be12045634cea93a504e1ab2f2ae24eed7f2d359
ARG COMPOSE_SHA256_ARM64=e169103deb35aa6633a78eca0a2a0658275d573dd689a33c839c71badfa00cce
RUN case "${TARGETARCH}" in \
      amd64) asset="docker-compose-linux-x86_64"; sum="${COMPOSE_SHA256_AMD64}" ;; \
      arm64) asset="docker-compose-linux-aarch64"; sum="${COMPOSE_SHA256_ARM64}" ;; \
      *) echo "unsupported architecture: ${TARGETARCH}" >&2; exit 1 ;; \
    esac \
    && mkdir -p /usr/libexec/docker/cli-plugins \
    && curl -fSL "https://github.com/docker/compose/releases/download/${COMPOSE_VERSION}/${asset}" -o /usr/libexec/docker/cli-plugins/docker-compose \
    && echo "${sum}  /usr/libexec/docker/cli-plugins/docker-compose" | sha256sum -c - \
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
