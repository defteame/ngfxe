#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# The gateway's publish, run by the only job of a workflow that may write ngfxe's packages, from the commit the
# workflow runs (never from what a build job made), after the guard and with no build tool of the repository's:
#
#   build IMAGE_TAR   the image a build job made (a docker archive) pushed as VERSION, then the chart packaged with that
#                     image's digest in its values, as VERSION
#   relabel PREVIOUS  a release that changed nothing of the gateway: the previous release's image tagged VERSION by its
#                     digest (the same image), and its chart repackaged as VERSION (the same values) -- nothing restarts
#
# Each chart is held to the guard again before it is pushed (its own version). The environment: VERSION (`cargo xtask
# release version`'s, handed over by the workflow), OWNER (the registry's namespace), GHCR_USER and GHCR_TOKEN (the
# job's own token, its packages: write), RUNNER_TEMP; REGISTRY another registry than ghcr.io (a local one for a test,
# plain HTTP on loopback). Docker's and helm's settings are the run's own.
set -euo pipefail
mode="${1:?usage: deploy/publish/gateway.sh build IMAGE_TAR | relabel PREVIOUS}"
arg="${2:?usage: deploy/publish/gateway.sh build IMAGE_TAR | relabel PREVIOUS}"
: "${VERSION:?}" "${OWNER:?}" "${GHCR_USER:?}" "${GHCR_TOKEN:?}" "${RUNNER_TEMP:?}"

node deploy/publish/guard.mjs --version "$VERSION"

registry="${REGISTRY:-ghcr.io}"
image="$registry/$OWNER/ngfxe-gateway"
charts="oci://$registry/$OWNER/charts"
plain=()
case "$registry" in 127.0.0.1:* | localhost:*) plain=(--plain-http) ;; esac
work="$RUNNER_TEMP/publish"
rm -rf "$work"
mkdir -p "$work/out"
export DOCKER_CONFIG="$RUNNER_TEMP/docker"
export HELM_CONFIG_HOME="$RUNNER_TEMP/helm/config" HELM_CACHE_HOME="$RUNNER_TEMP/helm/cache" \
  HELM_DATA_HOME="$RUNNER_TEMP/helm/data" HELM_REGISTRY_CONFIG="$RUNNER_TEMP/helm/registry.json"
mkdir -p "$DOCKER_CONFIG" "$HELM_CONFIG_HOME" "$HELM_CACHE_HOME" "$HELM_DATA_HOME"
helm=$(deploy/publish/tool.sh helm)
printf '%s' "$GHCR_TOKEN" | docker login "$registry" -u "$GHCR_USER" --password-stdin >/dev/null
printf '%s' "$GHCR_TOKEN" | "$helm" registry login "$registry" -u "$GHCR_USER" --password-stdin "${plain[@]}" >/dev/null
trap 'docker logout "$registry" >/dev/null 2>&1 || true; "$helm" registry logout "$registry" >/dev/null 2>&1 || true' EXIT

case "$mode" in
  build)
    loaded=$(docker load -i "$arg" | sed -n 's/^Loaded image: //p' | head -n 1)
    [ -n "$loaded" ] || { echo "gateway: $arg holds no image" >&2; exit 1; }
    docker tag "$loaded" "$image:$VERSION"
    docker push --quiet "$image:$VERSION" >/dev/null
    digest=$(docker inspect --format '{{index .RepoDigests 0}}' "$image:$VERSION")
    digest=${digest#*@}
    cp -R deploy/charts/ngfxe-gateway "$work/ngfxe-gateway"
    if [ "$(grep -cx '  digest: ""' "$work/ngfxe-gateway/values.yaml")" != 1 ]; then
      echo "gateway: the chart's values.yaml has no one blank image.digest to carry the digest" >&2
      exit 1
    fi
    sed -i "s|^  digest: \"\"\$|  digest: $digest|" "$work/ngfxe-gateway/values.yaml"
    ;;
  relabel)
    "$helm" pull "$charts/ngfxe-gateway" --version "$arg" --destination "$work" "${plain[@]}"
    tar -xzf "$work/ngfxe-gateway-$arg.tgz" -C "$work"
    digest=$(sed -n 's/^  digest: \(sha256:[0-9a-f]\{64\}\)$/\1/p' "$work/ngfxe-gateway/values.yaml")
    [ -n "$digest" ] || { echo "gateway: the chart $arg carries no image digest" >&2; exit 1; }
    docker buildx imagetools create --tag "$image:$VERSION" "$image@$digest"
    ;;
  *)
    echo "usage: deploy/publish/gateway.sh build IMAGE_TAR | relabel PREVIOUS" >&2
    exit 2
    ;;
esac

"$helm" package "$work/ngfxe-gateway" --version "$VERSION" --app-version "$VERSION" --destination "$work/out" >/dev/null
chart="$work/out/ngfxe-gateway-$VERSION.tgz"
node deploy/publish/guard.mjs --version "$VERSION" --chart "$chart"
"$helm" push "$chart" "$charts" "${plain[@]}"
line="gateway $VERSION: $image@$digest, the chart $charts/ngfxe-gateway $VERSION ($mode)"
echo "$line"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then echo "$line" >>"$GITHUB_STEP_SUMMARY"; fi
# the digest for the run's wait on its deployment (deploy/argocd/wait.mjs)
if [ -n "${GITHUB_OUTPUT:-}" ]; then echo "digest=$digest" >>"$GITHUB_OUTPUT"; fi
