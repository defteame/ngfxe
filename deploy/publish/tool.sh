#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# A pinned tool of deploy/tools.toml -- its linux-amd64 archive, checked by its SHA-256 -- fetched into
# $RUNNER_TEMP/tools/NAME, and its path printed: what the publish step runs, beside the runner's own docker, with no
# build tool of the repository's (no cargo, no npm) in the job that holds the write.
#
#   deploy/publish/tool.sh NAME
set -euo pipefail
name="${1:?usage: deploy/publish/tool.sh NAME}"
line=$(awk -v t="[tools.$name]" '$0 == t { f = 1; next } /^\[/ { f = 0 } f && /^linux-amd64 = / { print; exit }' deploy/tools.toml)
url=$(sed -n 's/.*url = "\([^"]*\)".*/\1/p' <<<"$line")
sum=$(sed -n 's/.*sha256 = "\([0-9a-f]\{64\}\)".*/\1/p' <<<"$line")
member=$(sed -n 's/.*member = "\([^"]*\)".*/\1/p' <<<"$line")
if [ -z "$url" ] || [ -z "$sum" ] || [ -z "$member" ]; then
  echo "tool: deploy/tools.toml pins no linux-amd64 $name (url, sha256, member)" >&2
  exit 1
fi
dir="${RUNNER_TEMP:?}/tools/$name"
mkdir -p "$dir"
curl -fsSL --proto '=https' -o "$dir/archive" "$url"
echo "$sum  $dir/archive" | sha256sum -c - >/dev/null
case "$url" in
  *.tar.gz | *.tgz) tar -xzf "$dir/archive" -C "$dir" "$member" ;;
  *.zip) unzip -q -o "$dir/archive" "$member" -d "$dir" ;;
  *) mv "$dir/archive" "$dir/$member" ;;
esac
rm -f "$dir/archive"
chmod +x "$dir/$member"
echo "$dir/$member"
