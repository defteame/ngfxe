# SPDX-License-Identifier: MPL-2.0
#
# The PC-side phone tools: gnokii 0.6.31 and Gammu 1.42, to run against
# a phone on `ngfxe run --fbus-tcp PORT` (the emulator listening on the host). `cargo xtask phonetools` builds
# this image and runs run.sh in it (the tree's own, mounted over the copy below) against each target build, one
# phone for each tool (run.sh says why); by hand:
#
#     docker build -t ngfxe-phonetools:local tools/xtask/docker/phonetools
#     docker run --rm ngfxe-phonetools:local /phonetools/run.sh host.docker.internal PORT gammu
#     docker run --rm ngfxe-phonetools:local /phonetools/run.sh host.docker.internal PORT gnokii
#
# gnokii talks TCP itself (`connection = tcp`, no 0x55 preamble over TCP). Gammu 1.42 has no TCP connection and its
# proxyfbus cannot sync: run.sh, the session script beside this file, gives it a pty with
# socat.
#
# The base by tag and by digest (the multi-arch list of ubuntu:24.04, taken from Docker Hub on 2026-09-25): its
# archive is where gnokii-cli 0.6.31 and gammu 1.42 come from, and a rebuilt upstream image never changes the kit
# silently.
FROM ubuntu:24.04@sha256:008173c23f95b170204355c12626cb5a965d779a7e1283b09e9cffbb1bf33ca3
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        gnokii-cli gammu socat netcat-openbsd ca-certificates && rm -rf /var/lib/apt/lists/*
COPY run.sh /phonetools/run.sh
RUN chmod +x /phonetools/run.sh
