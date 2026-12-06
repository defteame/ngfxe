#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
#
# Checks, by hand, a fresh build against ngfxe's live public registry as someone who clones the repository and builds
# it with the documented commands meets it: no secret, no environment file of ngfxe's, no access code.
#
#   tools/public-registry-trial.sh [--from REPO] [--rev REV] [--keep]
#
# REPO (default: the public repository) is cloned at REV (default: its default branch), with its submodules, into a
# fresh folder outside every work tree. The command line is built there (`cargo build --release -p ngfxe-cli`, its own
# target), then:
#
#   1. the registry's index and signature over HTTPS, as any page or program fetches them: no credentials, readable
#      from any origin (Access-Control-Allow-Origin: *), byte ranges on a member;
#   2. `ngfxe images list --server ngfxe`: the index read, its signature checked against the keys built into the source;
#   3. `ngfxe images fetch ID --server ngfxe`: one flash image downloaded, every byte checked, put in the run's own die
#      cache;
#   4. `ngfxe run --flash DIE --steps 600M --screenshot`: the phone started from it.
#
# Requests carry only the tools' own User-Agent (curl's and the command line's); nothing about the person running it is
# sent. The folder is removed at the end unless --keep. Exit 0 when every step passes.
set -eu

from="https://github.com/defteame/ngfxe"
rev=""
keep=0
while [ $# -gt 0 ]; do
  case "$1" in
    --from) from="$2"; shift 2 ;;
    --rev) rev="$2"; shift 2 ;;
    --keep) keep=1; shift ;;
    *) echo "usage: tools/public-registry-trial.sh [--from REPO] [--rev REV] [--keep]" >&2; exit 2 ;;
  esac
done

registry="https://files.ngfxe.com/registry.json"
work="$(mktemp -d "${TMPDIR:-/tmp}/ngfxe-public-registry-trial.XXXXXX")"
cleanup() { if [ "$keep" = 0 ]; then rm -rf "$work"; else echo "public-registry-trial: kept $work"; fi; }
trap cleanup EXIT
say() { echo "public-registry-trial: $*"; }
fail() { echo "public-registry-trial: FAILED: $*" >&2; exit 1; }

say "1/4 the registry over HTTPS, as a page of another origin asks it"
headers="$work/headers.txt"
curl -fsS -o "$work/registry.json" -D "$headers" -H "Origin: https://example.invalid" "$registry" ||
  fail "$registry did not answer 200 without a code"
grep -qi '^access-control-allow-origin: \*' "$headers" || fail "$registry: no Access-Control-Allow-Origin: *"
if grep -qi '^access-control-allow-credentials:' "$headers"; then fail "$registry: credentials allowed"; fi
grep -qi '^etag:' "$headers" || fail "$registry: no ETag"
curl -fsS -o "$work/registry.json.sig" "$registry.sig" || fail "$registry.sig did not answer 200"
member="$(grep -o '"path": *"files/[0-9a-f]*\.nor\.gz"' "$work/registry.json" | head -1 | sed 's/.*"\(files\/[^"]*\)"/\1/')"
[ -n "$member" ] || fail "the index names no member"
curl -fsS -o /dev/null -D "$work/range.txt" -H "Range: bytes=0-1023" -H "Origin: https://example.invalid" \
  "https://files.ngfxe.com/$member" || fail "a member's range did not answer"
grep -q '^HTTP/[0-9.]* 206' "$work/range.txt" || fail "a member's range is not a 206"
say "    the index, its signature and a member's range, public"

say "2/4 a clean clone of $from${rev:+ at $rev}, its command line built"
git clone --quiet --recurse-submodules "$from" "$work/ngfxe"
if [ -n "$rev" ]; then
  git -C "$work/ngfxe" checkout --quiet "$rev"
  git -C "$work/ngfxe" submodule update --quiet --init
fi
CARGO_TARGET_DIR="$work/target" cargo build --quiet --release --locked -p ngfxe-cli --manifest-path "$work/ngfxe/Cargo.toml"
ngfxe="$work/target/release/ngfxe"
[ -x "$ngfxe" ] || ngfxe="$ngfxe.exe"
"$ngfxe" images list --server ngfxe --dies "$work/dies" | tee "$work/list.txt"
grep -q "signed by ngfxe's key" "$work/list.txt" || fail "the index is not signed by the keys built into the source"

say "3/4 one flash image down, checked, installed"
id="$("$ngfxe" images list --server ngfxe --dies "$work/dies" --json | grep -o '"id": *"[^"]*"' | head -1 |
  sed 's/.*"\([^"]*\)"$/\1/')"
[ -n "$id" ] || fail "the registry lists no flash image"
"$ngfxe" images fetch "$id" --server ngfxe --dies "$work/dies"
die="$(find "$work/dies" -name final.nor | head -1)"
[ -n "$die" ] || fail "no die installed"

say "4/4 the phone started from it"
"$ngfxe" run --flash "$die" --steps 600M --screenshot "$work/started.png"
[ -s "$work/started.png" ] || fail "no screenshot"
say "ok: $id listed, fetched, checked and run from a clean clone (the screenshot $work/started.png)"
