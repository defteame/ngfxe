# syntax=docker/dockerfile:1.7
# SPDX-License-Identifier: MPL-2.0
#
# The local stack's site (compose.yaml beside this file): the app's build as the hosted site serves it (static files at
# `/`, the environment's `env.json` beside them, the firmware studio at `/studio/`, one origin, one theme) on nginx,
# with the site policy's headers (`ngfxe-site-policy`, rendered by `cargo xtask app render --nginx` as the hosted site's
# `_headers`) and a published images folder at /images/ (a bind mount). Built from the repository's root, with this
# folder's Dockerfile.dockerignore:
#
#     docker build -f deploy/local/Dockerfile --build-arg NGFXE_GW_PORT=8434 -t ngfxe-site:local .
#
# NGFXE_GW_PORT is the port the stack publishes its gateway on: the page's env.json names the gateway there, and its
# CSP lets the page connect to it. The flash images are Nokia's firmware and never part of the image.

# Node, for the web workspace's builds in the build stage, by tag and digest (Docker Hub, 2026-09-30) so a rebuilt
# upstream image never changes the build silently. Move both together, the version with `.node-version` (xtask's tests
# hold this line to it).
ARG NODE_IMAGE=node:22.23.2-bookworm-slim@sha256:48e4b67d85f87bd551df43704e24d252f56cc5f8e9718841aace50f19948f0f9

FROM ${NODE_IMAGE} AS node

# ---------------------------------------------------------------------------------------------------------------------
# build: rust-toolchain.toml's toolchain by tag and digest (as tools/xtask/docker/Dockerfile and the gateway's), with
# Node, the binaryen release `cargo xtask web` optimises with (deploy/tools.toml's `[binaryen]` version and hashes,
# which xtask's tests hold these lines to), and wasm-bindgen-cli at the version Cargo.lock pins (xtask installs it on
# demand). Output: /out/app (the web app), /out/env (the environment's files), /out/site.conf (nginx's server block).
FROM rust:1.97.1@sha256:b1b3c9c0d921d7fa0a6d1f9ec7e4eab87f8c8ec97644c3d791450f131dec813f AS build
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s /usr/local/lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
 && ln -s /usr/local/lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx \
 && node --version && npm --version \
 && rustup target add wasm32-unknown-unknown
ARG TARGETARCH
ARG BINARYEN=version_133
RUN set -eu; \
    case "${TARGETARCH:-amd64}" in \
      amd64) arch=x86_64;  sum=2dc9c7813f5375db93d96ead4b78222fcc3e2677bbb832297af4797782a37489 ;; \
      arm64) arch=aarch64; sum=89c07ea56faf38d0fbecf36ca8ec0721756716185f265b568e133d427f299bf8 ;; \
      *) echo "no binaryen for ${TARGETARCH}" >&2; exit 1 ;; \
    esac; \
    curl -fsSL -o /tmp/binaryen.tgz \
      "https://github.com/WebAssembly/binaryen/releases/download/${BINARYEN}/binaryen-${BINARYEN}-${arch}-linux.tar.gz"; \
    echo "${sum}  /tmp/binaryen.tgz" | sha256sum -c -; \
    tar -xzf /tmp/binaryen.tgz -C /opt; \
    rm /tmp/binaryen.tgz; \
    /opt/binaryen-${BINARYEN}/bin/wasm-opt --version
ENV NGFXE_WASM_OPT=/opt/binaryen-version_133/bin/wasm-opt
WORKDIR /src
COPY . .
# the target directory and the registries in build caches: a rebuild compiles what changed
RUN --mount=type=cache,id=ngfxe-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=ngfxe-target,target=/src/target \
    --mount=type=cache,id=ngfxe-npm,target=/root/.npm \
    cargo xtask web build --out /out \
 && test -f /out/app/index.html && test -f /out/app/pass/index.html && test -f /out/studio/index.html
# the environment after the build: another gateway port renders again without building the app again
ARG NGFXE_GW_PORT=8434
RUN --mount=type=cache,id=ngfxe-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=ngfxe-target,target=/src/target \
    cargo xtask app render --env local --out /out/env \
      --relay "http://127.0.0.1:${NGFXE_GW_PORT}/api/internet/v1" --nginx /out/site.conf

# ---------------------------------------------------------------------------------------------------------------------
# site: nginx's stable release on Alpine, by tag and digest (Docker Hub; 1.30.5-alpine, pushed 2026-09-26, past the
# version-age rule). Move both together. Nothing but the server block and the files.
FROM nginx:1.30.5-alpine@sha256:0985e772fb9f729e6fa0980da05fca5d9c468e870eed43071545afa9d2e27d94 AS site
COPY --from=build /out/site.conf /etc/nginx/conf.d/default.conf
COPY --from=build /out/app /usr/share/nginx/html
COPY --from=build /out/studio /usr/share/nginx/html/studio
COPY --from=build /out/env/env.json /usr/share/nginx/html/env.json
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=3 \
  CMD ["wget", "-q", "-O", "/dev/null", "http://127.0.0.1:8080/env.json"]
