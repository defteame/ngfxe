#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
#
# linux-leg.sh -- the Linux leg of the gate, inside ngfxe-linux (tools/xtask/docker/Dockerfile; `cargo xtask docker` runs
# it). The working tree's files -- tracked, and untracked but not ignored: the list /out/files.lst that xtask writes,
# NUL-separated -- are copied from the read-only mount /src to /w, which is made a git work tree with the copy as its
# one commit (`git init`, `git add -A`, `git commit`: a checkout is one, with a history -- the tools' refusals to keep
# phone output, firmware or scratch inside one are tested on the tree they run in, `.git` in an ancestor being what
# they look for, and the A/B cache's build key is read from the tree's own commits, `git rev-parse HEAD`; the commit's
# author is the leg's, no person's); then the workspace is built, linted and tested with the lockfile as committed:
#
#   build   cargo build  --workspace --all-targets --locked
#   clippy  cargo clippy --workspace --all-targets --locked -- -D warnings      (every warning an error)
#   test    cargo nextest run --workspace --locked --no-tests=pass
#   doc     cargo test --doc --workspace --locked
#
# Each step's output goes to /out/<step>.log and one line `<step> rc=N secs=S` to stdout, which xtask reads. A step
# runs even when an earlier one failed, so every diagnostic is reported. Tests that need firmware or dies skip loudly:
# the container has none of them. No package is left out: every one builds on Linux.
set -uo pipefail

rm -rf /w && mkdir -p /w
t=$SECONDS
{
  tar -C /src --null -T /out/files.lst -cf - | tar -C /w -xf - \
    && git -c init.defaultBranch=main init -q /w \
    && git -C /w add -A \
    && git -C /w -c user.name='ngfxe linux leg' -c user.email='linux-leg@ngfxe.invalid' -c commit.gpgsign=false \
      commit -q -m 'the working tree, as copied for the Linux leg'
} > /out/copy.log 2>&1
echo "copy rc=$? secs=$((SECONDS - t))"
cd /w || exit 1
export CARGO_TARGET_DIR=/target

step() {
  local name=$1 t0=$SECONDS rc
  shift
  "$@" > "/out/$name.log" 2>&1
  rc=$?
  echo "$name rc=$rc secs=$((SECONDS - t0))"
}

step build cargo build --workspace --all-targets --locked
step clippy cargo clippy --workspace --all-targets --locked -- -D warnings
step test cargo nextest run --workspace --locked --no-tests=pass
step doc cargo test --doc --workspace --locked
