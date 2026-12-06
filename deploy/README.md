<!-- SPDX-License-Identifier: MPL-2.0 -->

# Running an ngfxe site

The ways to run an ngfxe site, and ngfxe's own hosting. A site is the static app and, beside it, the gateway, the
small server that carries the emulated phones' internet
([`ngfxe-gateway`](../src/hosting/apps/ngfxe-gateway/README.md)). To run one of your own, see
[hosting ngfxe yourself](../docs/guide/self-hosting.md): a deployment of your own takes the gateway's image by digest
and its chart by version from ngfxe's releases.

To run a site:

- [`local/`](local/): the local stack, the app and the gateway under Docker Compose (`cargo xtask app local-trial`
  builds and checks it).
- [`charts/ngfxe-gateway/`](charts/ngfxe-gateway/): the gateway's Helm chart, for any Kubernetes, published as
  `oci://ghcr.io/defteame/charts/ngfxe-gateway`.
- [`env/`](env/): the app's environment files (`ngfxe.env/1`): where the phones' internet goes, whether the host links
  are on, the access gate, where the flash images come from; `local.json` is the local stack's.
- [`tools.toml`](tools.toml): the tools `cargo xtask deploy check` runs, each by its SHA-256, and the pins other files
  spell out (the web build's Binaryen, the gate's own tools).

ngfxe's own hosting:

- `charts/ngfxe-gateway/values-dev.yaml` and `values-prod.yaml`, `env/dev.json` and `env/prod.json`: the two hosted
  environments, dev (each build of main) and prod (each release).
- [`images/`](images/): the registry's flash images, their listings and the build server that makes them.
- [`workers/`](workers/): the Cloudflare Workers that serve ngfxe's app and site, and their configuration.
- [`publish/`](publish/): the publish step's guard, which lets a release out only from its tag's run; the gateway's
  push; and `tool.sh`, which fetches the publish step's pinned tools.
- [`release/`](release/): the release's guard, by which prod takes the build of the app that dev ran, never one built
  from the tag.
- [`bump/`](bump/), [`argocd/`](argocd/): a submodule's commit taken onto main; a deploy's wait until the gateway it
  published runs.

`cargo xtask deploy check` holds the chart and the workflows to their rules, with no account touched.
