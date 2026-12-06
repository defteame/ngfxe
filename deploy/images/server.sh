#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# The images' build server in Hetzner's project ngfxe-build, by its API (HCLOUD_TOKEN: that project's token, which
# reaches no other project):
#
#   create USER_DATA RUN   an Ubuntu 24.04 server (the runners' release: what it builds runs there) running USER_DATA
#                          (deploy/images/build-server.sh, its link written in), behind its own deny-all firewall,
#                          with its own SSH key whose private half is discarded (no login): the first of SERVER_TYPES
#                          (default cx43 cpx42, eight cores; four were too slow for three hours) in the first of
#                          SERVER_LOCATIONS (default fsn1 nbg1 hel1) that offers it
#   delete RUN             the run's server, firewall and key, found by their labels (a firewall goes only once its
#                          server has gone: retried for two minutes)
#   sweep                  any images server older than three hours (a run that died before its delete), and any images
#                          firewall or key three hours old whose server has gone
#
# Every object is labelled ngfxe.build=images and ngfxe.run=RUN. The token goes on curl's standard input, never its
# command line.
set -euo pipefail
: "${HCLOUD_TOKEN:?}"
API=https://api.hetzner.cloud/v1

api() {
  local method=$1 path=$2 data=${3:-}
  if [ -n "$data" ]; then
    printf 'Authorization: Bearer %s\n' "$HCLOUD_TOKEN" |
      curl -fsS --proto '=https' -X "$method" -H @- -H 'content-type: application/json' --data "$data" "$API$path"
  else
    printf 'Authorization: Bearer %s\n' "$HCLOUD_TOKEN" | curl -fsS --proto '=https' -X "$method" -H @- "$API$path"
  fi
}

labels() { jq -cn --arg run "$1" '{"ngfxe.build": "images", "ngfxe.run": $run}'; }

case "${1:-}" in
  create)
    user_data=${2:?usage: create USER_DATA RUN}
    run=${3:?usage: create USER_DATA RUN}
    tmp=$(mktemp -d)
    ssh-keygen -q -t ed25519 -N '' -C "ngfxe-images-$run" -f "$tmp/key"
    key=$(api POST /ssh_keys "$(jq -cn --arg n "ngfxe-images-$run" --arg k "$(cat "$tmp/key.pub")" \
      --argjson l "$(labels "$run")" '{name: $n, public_key: $k, labels: $l}')" | jq -r .ssh_key.id)
    rm -rf "$tmp"
    firewall=$(api POST /firewalls "$(jq -cn --arg n "ngfxe-images-$run" --argjson l "$(labels "$run")" \
      '{name: $n, rules: [], labels: $l}')" | jq -r .firewall.id)
    for type in ${SERVER_TYPES:-cx43 cpx42}; do
      for location in ${SERVER_LOCATIONS:-fsn1 nbg1 hel1}; do
        body=$(jq -cn --arg n "ngfxe-images-$run" --arg t "$type" --arg loc "$location" --rawfile ud "$user_data" \
          --argjson key "$key" --argjson fw "$firewall" --argjson l "$(labels "$run")" \
          '{name: $n, server_type: $t, image: "ubuntu-24.04", location: $loc, ssh_keys: [$key],
            firewalls: [{firewall: $fw}], user_data: $ud, labels: $l, start_after_create: true,
            public_net: {enable_ipv4: true, enable_ipv6: true}}')
        if id=$(api POST /servers "$body" | jq -r .server.id); then
          echo "server: ngfxe-images-$run ($id), a $type in $location"
          exit 0
        fi
        echo "server: no $type in $location; the next"
      done
    done
    echo "server: no location gave any of ${SERVER_TYPES:-cx43 cpx42} (SERVER_TYPES, SERVER_LOCATIONS)" >&2
    exit 1
    ;;
  delete)
    run=${2:?usage: delete RUN}
    for id in $(api GET "/servers?label_selector=ngfxe.run%3D$run" | jq -r '.servers[].id'); do
      api DELETE "/servers/$id" >/dev/null && echo "server: $id deleted"
    done
    # a firewall is let go only once its server has gone
    for _ in $(seq 1 30); do
      [ "$(api GET "/servers?label_selector=ngfxe.run%3D$run" | jq '.servers | length')" = 0 ] && break
      sleep 10
    done
    # Hetzner answers 422 while the firewall is still applied to the server being deleted: tried again
    for id in $(api GET "/firewalls?label_selector=ngfxe.run%3D$run" | jq -r '.firewalls[].id'); do
      gone=
      for _ in $(seq 1 12); do
        if api DELETE "/firewalls/$id" >/dev/null 2>&1; then
          gone=1
          break
        fi
        sleep 10
      done
      if [ -n "$gone" ]; then echo "firewall: $id deleted"; else echo "firewall: $id still in use (the next sweep)"; fi
    done
    for id in $(api GET "/ssh_keys?label_selector=ngfxe.run%3D$run" | jq -r '.ssh_keys[].id'); do
      api DELETE "/ssh_keys/$id" >/dev/null && echo "key: $id deleted"
    done
    ;;
  sweep)
    cutoff=$(date -u -d '3 hours ago' +%s)
    api GET "/servers?label_selector=ngfxe.build%3Dimages" |
      jq -r '.servers[] | "\(.labels["ngfxe.run"]) \(.created)"' |
      while read -r run created; do
        if [ "$(date -u -d "$created" +%s)" -lt "$cutoff" ]; then
          echo "sweep: run $run's server, made $created"
          "$0" delete "$run"
        fi
      done
    # a firewall or key left by a delete that ran too soon: let go once three hours old, its server gone
    for kind in firewalls ssh_keys; do
      api GET "/$kind?label_selector=ngfxe.build%3Dimages" |
        jq -r --arg k "$kind" '.[$k][] | "\(.id) \(.labels["ngfxe.run"]) \(.created)"' |
        while read -r id run created; do
          [ "$(date -u -d "$created" +%s)" -lt "$cutoff" ] || continue
          [ "$(api GET "/servers?label_selector=ngfxe.run%3D$run" | jq '.servers | length')" = 0 ] || continue
          if api DELETE "/$kind/$id" >/dev/null; then echo "sweep: run $run's ${kind%s} $id"; else echo "sweep: run $run's ${kind%s} $id left"; fi
        done
    done
    ;;
  *)
    echo "usage: deploy/images/server.sh create USER_DATA RUN | delete RUN | sweep" >&2
    exit 2
    ;;
esac
