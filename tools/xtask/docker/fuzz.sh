#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
#
# fuzz.sh SECS TARGET... -- the fuzz smoke of the `long` tier, inside ngfxe-fuzz (tools/xtask/docker/Dockerfile, the `fuzz`
# stage: cargo-fuzz on the pinned nightly $NGFXE_FUZZ_TOOLCHAIN; `cargo xtask fuzz` runs it). The working tree is copied
# as for the Linux leg (/out/files.lst), the harnesses' synthetic seeds are written into the corpora (ngfxe-fuzz-seeds,
# stable), tools/fuzz/ngfxe-fuzz-targets/'s targets are built once with debug assertions (so an overflow is a crash, as in the gate's profile),
# and each target runs for SECS seconds from its corpus /corpus/<target> -- a named volume, so the corpora grow from run
# to run and never touch the tree (they are never committed: no emulator output in git).
#
# One line `<target> rc=N secs=S` per target on stdout; libFuzzer's log in /out/fuzz-<target>.log; a crash's input
# copied to /out/artifacts/<target>/ (synthetic inputs only: the targets are never seeded with firmware). A sanitizer's
# report names functions, files and lines: the image has no llvm-symbolizer, so ASan asks binutils' addr2line, which
# reads the targets' line tables (tools/fuzz/ngfxe-fuzz-targets/'s release profile keeps `debug = 1`).
set -uo pipefail
export ASAN_OPTIONS="${ASAN_OPTIONS:+$ASAN_OPTIONS:}allow_addr2line=1"

secs=$1
shift
rm -rf /w && mkdir -p /w
t=$SECONDS
tar -C /src --null -T /out/files.lst -cf - | tar -C /w -xf -
echo "copy rc=$? secs=$((SECONDS - t))"
cd /w || exit 1
tc="+${NGFXE_FUZZ_TOOLCHAIN:?the fuzz stage sets NGFXE_FUZZ_TOOLCHAIN}"

# the harnesses' synthetic seeds into the corpora (stable: the workspace's own toolchain)
t=$SECONDS
CARGO_TARGET_DIR=/target/stable cargo run --quiet --locked -p ngfxe-fuzz --bin ngfxe-fuzz-seeds -- /corpus "$@" \
  > /out/fuzz-seeds.log 2>&1
echo "seeds rc=$? secs=$((SECONDS - t))"

export CARGO_TARGET_DIR=/target/fuzz

t=$SECONDS
cargo "$tc" fuzz build --fuzz-dir tools/fuzz/ngfxe-fuzz-targets --debug-assertions > /out/fuzz-build.log 2>&1
echo "build rc=$? secs=$((SECONDS - t))"

for target in "$@"; do
  mkdir -p "/corpus/$target"
  t=$SECONDS
  cargo "$tc" fuzz run --fuzz-dir tools/fuzz/ngfxe-fuzz-targets --debug-assertions "$target" "/corpus/$target" -- \
    -max_total_time="$secs" -rss_limit_mb=2048 -timeout=20 -print_final_stats=1 > "/out/fuzz-$target.log" 2>&1
  rc=$?
  echo "$target rc=$rc secs=$((SECONDS - t))"
  if [ -d "tools/fuzz/ngfxe-fuzz-targets/artifacts/$target" ]; then
    mkdir -p /out/artifacts && cp -r "tools/fuzz/ngfxe-fuzz-targets/artifacts/$target" /out/artifacts/
  fi
done
