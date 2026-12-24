# syntax=docker/dockerfile:1
#
# Diagrove image, built by Coolify from git on the shared server (docs/deploy.md).
# Two variants, chosen by the build argument DIAGROVE_IMAGE:
#
#   web     (default) the editor at / and the read-only viewer at /viewer/, served
#           as static files by nginx on port 80.
#   server  diagrove-server (crates/server) on port 8080: the same editor and viewer
#           from DIAGROVE_STATIC_DIR, plus sign-in, the API and documents in Postgres.
#
#   docker build .                                # web
#   docker build --build-arg DIAGROVE_IMAGE=server .
#
# Coolify passes DIAGROVE_IMAGE when the application has it as a build-time variable;
# deploy/coolify/setup.sh --switch sets it. BuildKit builds only the stages the
# chosen variant needs, so the web build never compiles the server.
#
# The Rust build is capped to a few cores and its caches live in BuildKit cache
# mounts that persist between deploys.

ARG DIAGROVE_IMAGE=web

FROM rust:1-bookworm AS toolchain
WORKDIR /src

# Cores the Rust build may use. The server is shared with other apps; keep this
# well under its core count.
ARG CARGO_BUILD_JOBS=4
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS} \
    CARGO_TERM_COLOR=never \
    CARGO_TARGET_DIR=/cache/target

# rust-toolchain.toml selects the toolchain and the wasm32 target; rustup in the
# base image installs them on first use.
COPY rust-toolchain.toml ./
RUN rustup show active-toolchain

COPY . .

# The editor and viewer bundles, in /site: the editor at the root, the viewer
# under viewer/, and version.json.
FROM toolchain AS site

# Coolify passes the commit being built when "include source commit in build" is on.
ARG SOURCE_COMMIT=unknown

# The registry and git caches are locked: this stage and the server stage otherwise
# unpack the same crate at once and one fails with "File exists" (v0.4.0's first
# production build did). The two stages therefore build one after the other.

RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,target=/cache/target \
    set -eu; \
    # The build scripts install wasm-bindgen-cli under target/web-tools; point
    # that at the cache too so it is installed once.
    ln -sfn /cache/target target; \
    scripts/build-web.sh; \
    scripts/build-app.sh; \
    rm target; \
    mkdir -p /site/viewer; \
    cp -R dist-editor/. /site/; \
    cp -R dist/. /site/viewer/; \
    printf '{"commit":"%s","built":"%s"}\n' "$SOURCE_COMMIT" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
      > /site/version.json

# The native server binary. Queries are not checked against a database at
# build time (crates/store), so no database is needed here.
FROM toolchain AS server-build
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,target=/cache/target \
    set -eu; \
    test -f crates/server/Cargo.toml || \
      { echo "crates/server does not exist on this commit; build the web variant" >&2; exit 1; }; \
    cargo build --locked --release -p diagrove-server --bin diagrove-server; \
    install -D -m 0755 /cache/target/release/diagrove-server /out/diagrove-server

FROM nginx:1.27-alpine AS web
COPY deploy/nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=site /site /usr/share/nginx/html
EXPOSE 80
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s \
  CMD wget -q -O /dev/null http://127.0.0.1/healthz || exit 1

FROM debian:bookworm-slim AS server
# ca-certificates for the OAuth providers; curl for the health check.
RUN set -eu; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates curl; \
    rm -rf /var/lib/apt/lists/*; \
    useradd --system --uid 10001 --home-dir /var/lib/diagrove --shell /usr/sbin/nologin diagrove; \
    install -d -o diagrove -g diagrove -m 0750 /var/lib/diagrove
COPY --from=server-build /out/diagrove-server /usr/local/bin/diagrove-server
COPY --from=site /site /srv/diagrove
# The rest of the configuration (database, sign-in, signup) comes from the
# environment at run time: docs/deploy.md, "Configuration".
ENV DIAGROVE_STATIC_DIR=/srv/diagrove \
    DIAGROVE_DATA_DIR=/var/lib/diagrove \
    DIAGROVE_LISTEN=0.0.0.0:8080 \
    DIAGROVE_LOG=info
USER diagrove
WORKDIR /var/lib/diagrove
EXPOSE 8080
# /healthz answers 200 only when the database does (08, "Service").
HEALTHCHECK --interval=30s --timeout=3s --start-period=20s \
  CMD curl -fsS -o /dev/null http://127.0.0.1:8080/healthz || exit 1
ENTRYPOINT ["/usr/local/bin/diagrove-server"]

FROM ${DIAGROVE_IMAGE}
