# syntax=docker/dockerfile:1.7
# SPDX-License-Identifier: MPL-2.0
#
# ngfxe-gateway's image: one static linux/amd64 musl binary and its notices on distroless, both stages pinned by
# digest, run as the image's unprivileged user. Built from the repository's root with this folder's
# Dockerfile.dockerignore (the workspace's manifests and sources only):
#
#     docker build --platform linux/amd64 -f src/hosting/apps/ngfxe-gateway/Dockerfile -t ngfxe-gateway:local .
#
# or `cargo xtask gateway image`, which also runs its tests. Configured by the environment alone (README.md beside
# this file), the same image under Compose or Kubernetes: the API on 8080, the health checks (/livez, /readyz) on 8081,
# the metrics alone on 8082.

# build: rust-toolchain.toml's toolchain by tag and digest (as tools/xtask/docker/Dockerfile; Docker Hub, 2026-09-25)
# with musl's C tools for ring, built for x86_64-unknown-linux-musl (static: no libc in the image). Unwinding, not
# aborting: a panic ends one connection's task, never the gateway.
FROM rust:1.97.1@sha256:b1b3c9c0d921d7fa0a6d1f9ec7e4eab87f8c8ec97644c3d791450f131dec813f AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends musl-tools \
 && rm -rf /var/lib/apt/lists/* \
 && rustup target add x86_64-unknown-linux-musl
ENV CC_x86_64_unknown_linux_musl=musl-gcc \
    CARGO_PROFILE_RELEASE_PANIC=unwind \
    CARGO_PROFILE_RELEASE_DEBUG=0 \
    CARGO_PROFILE_RELEASE_STRIP=symbols \
    CARGO_TERM_COLOR=never
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p ngfxe-gateway --target x86_64-unknown-linux-musl \
 && mkdir -p /out \
 && cp target/x86_64-unknown-linux-musl/release/ngfxe-gateway /out/ngfxe-gateway \
 && /out/ngfxe-gateway --version

# notices: the third-party notices of what the program carries (its crates, musl, the Rust standard library: `cargo
# xtask notices gateway`) with ngfxe's LICENSE and NOTICE, copied into /usr/share/doc/ngfxe-gateway/. `cargo xtask
# gateway image` passes them as the build context `notices`; a plain `docker build` leaves the folder empty.
FROM scratch AS notices

# runtime: distroless static, nonroot (uid 65532; CA certificates for the fetcher's TLS; no shell, no package manager).
# Tag and digest read 2026-10-24 (gcr.io), moved together. Outside the version-age rule: distroless records no creation
# date, and gcr.io's tag list has no entry for the current tag.
FROM gcr.io/distroless/static-debian12:nonroot@sha256:afa5c872c891853ca7fcf1f12c3edb23f7eeef36189728842dd51042ff57f7ab
# `licenses` is ngfxe's own code's; the description names where the other projects' licences are (the crates and musl
# in THIRD-PARTY-NOTICES.txt; the base layer is distroless's).
LABEL org.opencontainers.image.title="ngfxe-gateway" \
      org.opencontainers.image.description="The hosted gateway: the web phone's fetches under the hosted policy, cross-origin, gated, limited. ngfxe's code is MPL-2.0; the other projects' code it carries is named with its licences in /usr/share/doc/ngfxe-gateway/THIRD-PARTY-NOTICES.txt, and its base layer is distroless's static image" \
      org.opencontainers.image.source="https://github.com/defteame/ngfxe" \
      org.opencontainers.image.licenses="MPL-2.0"
COPY --from=build /out/ngfxe-gateway /ngfxe-gateway
COPY --from=notices / /usr/share/doc/ngfxe-gateway/
USER nonroot:nonroot
ENV NGFXE_GW_LISTEN=0.0.0.0:8080 \
    NGFXE_GW_ADMIN=0.0.0.0:8081 \
    NGFXE_GW_METRICS_PORT=8082
EXPOSE 8080 8081 8082
HEALTHCHECK --interval=10s --timeout=3s --start-period=5s --retries=3 CMD ["/ngfxe-gateway", "health"]
STOPSIGNAL SIGTERM
ENTRYPOINT ["/ngfxe-gateway"]
CMD ["serve"]
