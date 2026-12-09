<!-- SPDX-License-Identifier: MPL-2.0 -->

# Hosting ngfxe yourself

A site of ngfxe is static files, since the emulator runs in each visitor's browser, and, for the phones' internet,
one small server beside them: the gateway, `ngfxe-gateway`
([the phone's internet](../architecture/apps.md#the-phones-internet)). There is no backend and no database: what
visitors make stays in their browsers. For yourself alone, [`npm run preview`](running-ngfxe.md#the-web-app) is
enough. `deploy/` holds the ways to run both ([its index](../../deploy/README.md)).

| Part | What | Made by |
|---|---|---|
| the app | static files, their `_headers` and `env.json` | `cargo xtask web`, `cargo xtask app render` |
| the gateway | a stateless server on an origin of its own, called with CORS | its image, from `src/hosting/apps/ngfxe-gateway` |
| flash images (optional) | a published folder at `/images/` or on another host, which `env.json` names | `ngfxe factory publish --out DIR` |

Without a registry of your own, the app offers no flash images to download: ngfxe's registry answers ngfxe's own sites
only. People still build theirs from firmware or import them. The flash images are Nokia's firmware: a registry of your
own is for you, or for people you know have the right to them.

## The local stack

`deploy/local/` runs a whole site on this computer with [Docker Compose](https://docs.docker.com/compose/): the app on
[nginx](https://nginx.org) with the site's headers (the firmware studio at `/studio/`, a published images folder at
`/images/`) and a gateway built from this checkout.

```sh
cd deploy/local
cp .env.example .env                                  # the ports, the images folder, the gateway's internet
ngfxe factory publish --out ../../../ngfxe-images     # the registry's flash images, beside the checkout
docker compose up -d --build                          # the first build takes several minutes
```

Open `http://127.0.0.1:8433/`, not `localhost`: the gateway answers one origin. `.env` sets the ports, the images
folder, the phones' internet (`NGFXE_GW_INTERNET`: the trials' canned sites, offline, or `network`) and their direct
connections (`NGFXE_GW_RELAY`). `docker compose down` stops it. `cargo xtask app local-trial --port FIRST` builds,
checks and removes a stack of its own.

## A gateway beside the preview

For the phones' internet under `npm run preview`, start a gateway at the repository's root:

```sh
NGFXE_GW_ENV=local NGFXE_GW_ORIGIN=http://127.0.0.1:8431 NGFXE_GW_INTERNET=canned:tests/scenarios/internet \
  cargo run --release -p ngfxe-gateway
```

It listens on `127.0.0.1:8434`, where the preview's page looks, and needs no access code. `NGFXE_GW_INTERNET=network`
reaches the public internet instead of the test sites.

## The static site

Build once, then lay an environment's files over the app:

```sh
cargo xtask web build --out DIR                                # DIR/app (with its skins and sounds), DIR/studio
cargo xtask app render --env-file my-env.json --out DIR/app   # your environment's file
cargo xtask app render --env local --out DIR/app              # or one of deploy/env/
```

The render checks the environment file and writes `env.json` and `_headers`. On a site with an access code it also
writes `pass/gate.json` and points the installed app's start (`manifest.webmanifest`) at the access link's page, so
render over the build, as above.

Serve `DIR/app/` at the site's root and `DIR/studio/` at `/studio/`, over HTTPS, from a static host that applies
`_headers`: the content security policy (the gateway's origin in its `connect-src`), the cross-origin isolation that
makes the phone's own DSP code faster, and the service worker's caching. With `--env local`, `--nginx FILE` also
writes them as the local stack's nginx server block.

## The environment files

`env.json` (`ngfxe.env/1`) holds what differs between sites; the build is the same. Start from a small file for a site
open to all -- `{ "schema": "ngfxe.env/1", "env": "mine", "public": true, "registry": null, "links": null }`, a site
with no registry, no PC tools and no internet for the phones beyond the operator -- and add the fields below
as your site has them: its own origins (`app`, `site`), its gateway (`internet`), its PC tools (`links`: `"bridge"`)
and, behind an access code, its `gate` in place of `"public": true`. Without `public` its Diagnostics say it is
behind an access code; without `links` its pages aim at `ngfxe bridge` on the visitor's computer, whose addresses its
content security policy leaves out. `deploy/env/` holds ngfxe's own three files (`prod.json`, the public release's)
to compare with.

| Field | What |
|---|---|
| `env` | the environment's name, lower case; shown as a badge unless it is `prod` |
| `public` | open to all, with no `gate` |
| `internet` | the gateway: `relay`, its HTTPS URL ending in `/api/internet/v1`; `wire`, 1; `cookie`, the access code's cookie or `null`. Absent: the phones have no internet beyond the operator |
| `links` | `"bridge"`: `ngfxe bridge` on the visitor's own computer, whose four loopback addresses then join `connect-src`. The visitor starts it with `--allow-origin` and your site's origin; the page says so. Nothing is reached before they turn a link on. Or the WebSocket origin of a bridge of yours; or `null`: no PC tools |
| `gate` | the access code's `cookie` (a `__Secure-` name), the `domain` it is set for, its lifetime in `days` |
| `flags`, `overrides` | the feature flags the site sets ([the flags](../reference/flags.md)), and which overrides it allows: `any`, or `listed` (always for `prod`) |
| `app` | the app's own origin (`https://…`, no path), which a landing site built for the environment opens |
| `site` | the landing site's origin (`https://…`, no path); the app's name and *Help* link back to it. Absent: no link |
| `registry` | the registry the app lists: its index's URL (`https://files.example/registry.json`), its folder (ending in `/`), or a path on the site's own origin (`/images/`), asked with the site's cookies ([serving](../formats/registry.md#serving)); `null`: none. Absent: ngfxe's registry, which answers ngfxe's own sites only. Its origin joins `connect-src` |
| `diag` | a development build's diagnostics, sent to the gateway; its `note` is the Privacy notice's line. Never in `prod` |

## The gateway

`deploy/charts/ngfxe-gateway` is a [Helm](https://helm.sh) chart for one environment's gateway on
[Kubernetes](https://kubernetes.io) 1.30 or later, its pod
[restricted](https://kubernetes.io/docs/concepts/security/pod-security-standards/) and its file system read-only. It
is published to `oci://ghcr.io/defteame/charts/ngfxe-gateway` with every release (`X.Y.Z`) and every build of `main`
(`X.Y.Z-dev.N`), its image's digest in its values.

```sh
helm install gw oci://ghcr.io/defteame/charts/ngfxe-gateway --version VERSION \
  --set image.digest=sha256:<digest> --set env=prod --set origin=https://app.example.com --set gate.value=public
```

| Value | Sets |
|---|---|
| `image.repository`, `image.digest` | the image, by digest (required; a tag is refused) |
| `origin` | the app's one origin, exactly (required): the gateway answers no other page |
| `env` | `prod`, `dev` or `local`: `prod` and `dev` refuse a loopback origin and need a gate; `local` serves a loopback origin only |
| `gate.value`, `gate.secretName` | `public` or the access code's SHA-256; or a Secret whose key `NGFXE_GW_GATE` holds it |
| `relay` | the phones' direct connections (*Allow direct connections*: a Java app's sockets); off by default |
| `trustCloudflare` | keys each client by [Cloudflare](https://www.cloudflare.com)'s `CF-Connecting-IP`: only where nothing reaches the gateway around Cloudflare |
| `log`, `abuse`, `stop` | the gateway's own log kept on the pod, shipped to the cluster's collector with `log.ship`; the abusers' addresses, in a folder no log shipper sees; how a stop drains |
| `extraEnv` | any other gateway variable, such as `NGFXE_GW_OWN` (the server's own addresses, refused) |

[`values.yaml`](../../deploy/charts/ngfxe-gateway/values.yaml) explains every value and the variable it sets;
[the gateway's README](../../src/hosting/apps/ngfxe-gateway/README.md) every variable. With the relay on, the gateway
reaches the web's and mail's ports of public addresses: give it a network policy that allows that and nothing private.
CPU is a request, never a limit.

`cargo xtask gateway image --tag TAG --port FIRST` builds and tests the image (`linux/amd64`) and pushes nothing.
`cargo xtask deploy check` renders the chart with each of its `ci/` values and checks the workflows, with no account
touched.

As a plain container, set the variables yourself; `prod` and `dev` also need `NGFXE_GW_BUILD`, the image's digest
(`sha256:` and 64 lower-case hexadecimal digits). The gateway must be reachable at the URL `env.json` names.

## A private site

An access code keeps a site to the people you invite: 22 to 64 characters of base64url (22 hold 128 random bits).
The gateway holds its SHA-256 in lower-case hexadecimal, never the code. With [OpenSSL](https://www.openssl.org):

```sh
CODE=$(openssl rand -base64 16 | tr '+/' '-_' | tr -d '=')   # 22 characters
printf %s "$CODE" | sha256sum                                # the gate's value
```

`env.json`'s `gate` and `internet.cookie` and the gateway's `NGFXE_GW_COOKIE` (by default `__Secure-ngfxe_code_<env>`)
name the same cookie, whose domain must hold both the site and the gateway. A visitor opens the site once through
`/pass/#<code>`; the page keeps the code in the cookie, and the gateway admits only requests that carry it. Keeping the
static pages themselves private is your host's job.
