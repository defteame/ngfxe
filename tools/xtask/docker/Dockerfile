# SPDX-License-Identifier: MPL-2.0
#
# The Linux leg of the gate (the `default` tier) and the fuzz smoke's host (the `long` tier), as a Rust image: the
# workspace built, linted with clippy -D warnings and tested on Linux with the pinned toolchain. `cargo xtask docker`
# and `cargo xtask fuzz` build and run it; by hand:
#
#     docker build -t ngfxe-linux:1.97.1 --target linux tools/xtask/docker
#     docker build -t ngfxe-fuzz:1.97.1  --target fuzz  tools/xtask/docker
#
# Inside, the tree is mounted read-only at /src and copied to /w (linux-leg.sh, fuzz.sh); the target directory, the
# cargo registry and the fuzz corpora live in named volumes. gnokii and Gammu are the phonetools kit's
# (tools/xtask/docker/phonetools/), not this image's.

# rust-toolchain.toml's pin, by tag and by digest (the multi-arch list of rust:1.97.1 = rust:1.97.1-trixie, taken from
# Docker Hub on 2026-09-25): a rebuilt upstream image never changes the leg silently. Move both with the toolchain pin:
# xtask takes the images' tags from rust-toolchain.toml, and its unit test (linux/engine.rs) fails until this line, the
# two by-hand lines above, the `FROM rust:` of the gateway's and of the local stack's Dockerfiles (the same digest) and
# CONTRIBUTING.md follow.
FROM rust:1.97.1@sha256:b1b3c9c0d921d7fa0a6d1f9ec7e4eab87f8c8ec97644c3d791450f131dec813f AS linux

# The desktop core's audio (ngfxe-app-driver's `native`: cpal's ALSA backend) links libasound at build time, found
# through pkg-config. The two Tauri 2 programs -- the desktop app (ngfxe-desktop) and the tools
# studio's shell (ngfxe-fw-studio's `shell`) -- build against the system's web view and its toolkit, found the same way:
# WebKitGTK 4.1 (webkit2gtk-sys, javascriptcore-rs-sys), GTK 3 with GDK and its Wayland backend (gtk-sys, gdk-sys,
# gdkwayland-sys; rfd's file dialogs too) and libsoup 3 (soup3-sys); librsvg and Ayatana's appindicator are the rest of
# Tauri's Linux prerequisites (an app's icons, its tray), named so the image builds what a Linux developer's machine
# builds. The image has no display and no GPU. git makes linux-leg.sh's copy of the tree a work tree, as a checkout is
# (the base image has it; named so a slimmer base cannot drop it).
RUN apt-get update \
 && apt-get install -y --no-install-recommends pkg-config libasound2-dev git \
      libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev libayatana-appindicator3-dev \
 && rm -rf /var/lib/apt/lists/*

# rust-toolchain.toml's components and targets, so a run downloads nothing (the image's toolchain is the minimal profile)
RUN rustup component add rustfmt clippy \
 && rustup target add wasm32-unknown-unknown wasm32v1-none

# cargo-nextest at the version the gate's hosts use (deploy/tools.toml's `[gate]`), the project's prebuilt binary,
# checked by its release file's SHA-256 (move both together)
ARG NEXTEST_VERSION=0.9.146
ARG NEXTEST_SHA256=682c21b777c333e96fd532e114d3a5a894e0729ab88d94c0a9f20f8419695428
RUN curl -fsSL -o /tmp/nextest.tgz "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-${NEXTEST_VERSION}/cargo-nextest-${NEXTEST_VERSION}-x86_64-unknown-linux-gnu.tar.gz" \
 && echo "${NEXTEST_SHA256}  /tmp/nextest.tgz" | sha256sum -c - \
 && tar xzf /tmp/nextest.tgz -C "${CARGO_HOME}/bin" \
 && rm /tmp/nextest.tgz \
 && cargo nextest --version

WORKDIR /w

# ---------------------------------------------------------------------------------------------------------------------
# The fuzz stage: cargo-fuzz needs a nightly (sanitizer flags) and is Linux- and macOS-first. The nightly is pinned by
# date; `cargo +$NGFXE_FUZZ_TOOLCHAIN fuzz ...` overrides rust-toolchain.toml for tools/fuzz/ngfxe-fuzz-targets/ only.
FROM linux AS fuzz
ARG FUZZ_NIGHTLY=nightly-2026-09-24
ARG CARGO_FUZZ_VERSION=0.13.2
RUN rustup toolchain install "${FUZZ_NIGHTLY}" --profile minimal \
 && cargo install cargo-fuzz --version "${CARGO_FUZZ_VERSION}" --locked \
 && rm -rf "${CARGO_HOME}/registry"
ENV NGFXE_FUZZ_TOOLCHAIN=${FUZZ_NIGHTLY}
