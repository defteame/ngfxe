#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# The newest completed dev.yml run in which job JOB succeeded (a job skipped as unchanged, or failed, is no deploy),
# from the Actions API with the job's own token (GH_TOKEN, actions: read).
#
#   .github/scripts/last-deployed.sh JOB   the commit JOB last deployed from: the head of that run on main, if that
#                                          commit is in this history; else `none` (nothing to compare with: everything
#                                          is built)
set -euo pipefail
# A failed query inside `$(newest …)` stops the script like one outside it: bash's `-e` lapses in a command
# substitution, so a failed jobs query would count its run as a success, and a failed runs query as no run at all.
shopt -s inherit_errexit
usage="usage: .github/scripts/last-deployed.sh JOB"
: "${GITHUB_REPOSITORY:?}" "${GH_TOKEN:?}"

# newest QUERY JOB: `<id> <head sha>` of the newest of dev.yml's completed runs QUERY selects in which JOB succeeded;
# nothing where none did.
newest() {
  local runs id sha n
  runs=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/dev.yml/runs?$1&status=completed" \
    --jq '.workflow_runs[] | "\(.id) \(.head_sha)"')
  while read -r id sha; do
    [ -n "$id" ] || continue
    n=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$id/jobs?per_page=100" \
      --jq "[.jobs[] | select(.name == \"$2\" and .conclusion == \"success\")] | length")
    if [ "$n" != 0 ]; then
      echo "$id $sha"
      return 0
    fi
  done <<<"$runs"
}

job="${1:?$usage}"
found=$(newest "branch=main&per_page=50" "$job")
sha="${found#* }"
if [ -n "$found" ] && git cat-file -e "$sha^{commit}" 2>/dev/null; then echo "$sha"; else echo none; fi
