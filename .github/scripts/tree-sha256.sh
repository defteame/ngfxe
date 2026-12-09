#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# One SHA-256 for a folder's files as an artifact keeps them (hidden files and folders left out, as upload-artifact
# leaves them out): each file's SHA-256 and path (`sha256sum -b`'s lines, the same on Linux and in Git for Windows'
# bash), in byte order, digested once more. A job that hands a folder over gives it as an output, and a job that takes
# the folder holds its download to it before anything else; dev's app-build gives its build's in its own log too.
#
#   .github/scripts/tree-sha256.sh DIR           the folder's SHA-256
#   .github/scripts/tree-sha256.sh DIR SHA256    the folder held to it: one line and exit 0, or both named and exit 1
set -euo pipefail
dir="${1:?usage: .github/scripts/tree-sha256.sh DIR [SHA256]}"
got=$(cd "$dir" && find . -type f ! -path '*/.*' -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum -b -- |
  sha256sum | cut -d' ' -f1)
if [ $# -lt 2 ]; then
  echo "$got"
elif [ "$got" = "$2" ]; then
  echo "$dir: the files the job that made them gave (SHA-256 $got)"
else
  echo "$dir: not the files the job that made them gave: SHA-256 $got, that job's ${2:-none}" >&2
  exit 1
fi
