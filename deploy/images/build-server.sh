#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
#
# The images' build server, run once at its first boot as its user data (the workflow writes LINKS_URL into it): a
# temporary Ubuntu 24.04 server (the runners' release: what it builds runs there) holding no key, no token and no
# runner registration, only one presigned link to the links the workflow made for this run (`cargo xtask images
# links`: the source archive and the builds' inputs to read; its published folder, its program and its log to write;
# each valid a few hours). It
#
# 0. fetches those links and uploads its log at once, then every five minutes, so a server that stops early still says
#    where (a new server's first-boot updates hold apt's lock: the tools wait for it);
# 1. fetches the source (the tree, its submodule, its crates vendored) and the inputs, each checked by its SHA-256 and
#    placed at the path the seeding machine's library index gave it (`ngfxe library index`), so the recipes and the
#    images' keys match a local build's;
# 2. installs rustup by its pinned SHA-256 and the tree's toolchain, and builds `ngfxe` from the source, offline;
# 3. indexes the inputs (`ngfxe library index`) and makes the builds' flash images, publishing them through the links
#    (`ngfxe factory publish --out --upload`: each image, its stamp, the folder's manifest last) into the run's staging;
# 4. uploads the program it built (the workflow's publish step runs it on the staged folder) and its log, then
#    `done.json` (`{"ok":true}`, or false when a step failed), and powers off; the workflow deletes it.
#
# Nothing it reads or makes leaves but through those links.
set -uo pipefail

LINKS_URL='@@LINKS_URL@@'
RUSTUP=1.28.2
RUSTUP_SHA256=20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c
W=/work
# cloud-init runs this from a system service, which sets no HOME; rustup and cargo keep their homes under the work
# folder, named, not found
export HOME="${HOME:-/root}" CARGO_HOME="$W/cargo" RUSTUP_HOME="$W/rustup"

mkdir -p "$W"
cd "$W" || exit 1
exec > >(tee -a "$W/build.log") 2>&1

# the links are read with python3 (cloud-init's own, on every Ubuntu image), so the server can report from its first
# minute: before the tools are installed, and whatever stops it after
link() {
  python3 -c 'import json, sys; print(json.load(open(sys.argv[1])).get("put", {}).get(sys.argv[2], ""))' \
    "$W/links.json" "$1" 2>/dev/null
}
put() {
  local url
  url=$(link "$1")
  [ -n "$url" ] && curl -fsS --retry 3 -X PUT -H 'content-type: application/octet-stream' -T "$2" "$url"
}
finish() {
  DONE=1
  [ -n "${BEAT:-}" ] && kill "$BEAT" 2>/dev/null
  if [ -f "$W/links.json" ]; then
    printf '{"ok": %s, "step": "%s"}\n' "$1" "${STEP:-}" >"$W/done.json"
    put build.log "$W/build.log" || true
    put done.json "$W/done.json" || true
  fi
  sync
  poweroff
  exit 0
}
# anything that ends the script without its own `fail` still reports
trap '[ -n "${DONE:-}" ] || finish false' EXIT
step() {
  STEP="$*"
  echo "== $(date -u +%H:%M:%S) $*"
}
fail() {
  echo "build server: $*"
  finish false
}

step "the links"
curl -fsS --retry 5 --retry-all-errors -o "$W/links.json" "$LINKS_URL" || fail "the links"
put build.log "$W/build.log" || true
# the log, again every five minutes: the workflow prints its steps' lines as it waits
( while sleep 300; do put build.log "$W/build.log" >/dev/null 2>&1 || true; done ) &
BEAT=$!

step "the tools"
export DEBIAN_FRONTEND=noninteractive
# a new server's own first-boot updates hold apt's lock for minutes: wait for it, and try again
ok=
for _ in 1 2 3 4 5 6 7 8 9 10; do
  if apt-get -o DPkg::Lock::Timeout=300 update -qq &&
    apt-get -o DPkg::Lock::Timeout=300 install -y -qq --no-install-recommends ca-certificates curl jq build-essential \
      pkg-config >/dev/null; then
    ok=1
    break
  fi
  echo "apt-get: busy or failed; again in 30 s"
  sleep 30
done
[ -n "$ok" ] || fail "apt-get"

step "the source"
curl -fsS --retry 3 -o "$W/source.tar.gz" "$(jq -r .source "$W/links.json")" || fail "the source"
{ mkdir -p "$W/src" && tar -xzf "$W/source.tar.gz" -C "$W/src"; } || fail "the source's archive"
rm -f "$W/source.tar.gz"

step "the inputs"
jq -c '.inputs[]' "$W/links.json" >"$W/inputs.jsonl"
while read -r i; do
  root=$(jq -r .root <<<"$i")
  path=$(jq -r .path <<<"$i")
  sha=$(jq -r .sha256 <<<"$i")
  case "$root" in firmwares | corpus) ;; *) fail "an input's root: $root" ;; esac
  case "$path" in /* | *..*) fail "an input's path: $path" ;; esac
  mkdir -p "$W/$root/$(dirname "$path")"
  curl -fsS --retry 3 -o "$W/$root/$path" "$(jq -r .url <<<"$i")" || fail "an input ($root/$path)"
  echo "$sha  $W/$root/$path" | sha256sum -c --quiet - || fail "an input's SHA-256 ($root/$path)"
done <"$W/inputs.jsonl"

step "rustup $RUSTUP and the tree's toolchain"
curl -fsS --retry 3 -o "$W/rustup-init" \
  "https://static.rust-lang.org/rustup/archive/$RUSTUP/x86_64-unknown-linux-gnu/rustup-init" || fail "rustup"
echo "$RUSTUP_SHA256  $W/rustup-init" | sha256sum -c --quiet - || fail "rustup's SHA-256"
{ chmod +x "$W/rustup-init" && "$W/rustup-init" -y -q --profile minimal --default-toolchain none; } || fail "rustup-init"
# shellcheck disable=SC1091
. "$CARGO_HOME/env" || fail "rustup's environment"
command -v cargo >/dev/null || fail "cargo, after rustup"

step "ngfxe, built from the source"
export CARGO_TARGET_DIR="$W/target"
# The hosted factory also builds the images offered only on dev.
(cd "$W/src" && cargo build --release --locked --offline -p ngfxe-cli --features tiku,wd2,upp-omap1) || fail "the build"
ngfxe="$W/target/release/ngfxe"

step "the dies"
export NGFXE_FIRMWARES="$W/firmwares" NGFXE_CORPUS="$W/corpus" NGFXE_LIBRARY="$W/ngfxe-library.tsv" NGFXE_CACHE="$W/cache"
mkdir -p "$NGFXE_FIRMWARES" "$NGFXE_CORPUS"
"$ngfxe" library index || fail "the library index"
jq '{schema: "ngfxe.links/1", method: "PUT", until: "",
     links: (.put | with_entries(select(.key | test("\\.([a-z0-9]{1,16}\\.gz|stamp\\.json)$|^manifest\\.json$"))))}' \
  "$W/links.json" >"$W/upload.json"
mapfile -t builds < <(jq -r '.builds[]' "$W/links.json")
(cd "$W" && "$ngfxe" factory publish --require-profile --out "$W/out" --upload "$W/upload.json" "${builds[@]}") || fail "the factory"

step "the program, for the publish step"
put ngfxe "$ngfxe" || fail "the program's upload"
finish true
