<!-- SPDX-License-Identifier: MPL-2.0 -->

# Registries

A registry is a place the apps download content from. This page is its design, for whoever works on ngfxe's code or
hosts a registry of their own.

A registry is one JSON index at a URL, listing entries, each with its files and their SHA-256, and optionally signed
beside it. The content is flash images (a phone's whole flash memory in one file, a [die](overview.md#words)). The
index is built to list other kinds of content too, from ngfxe's registry or from anyone's.

[`ngfxe.registry/1`](../formats/registry.md) is the format, field by field. In the code, `ngfxe-registry` reads and
writes the index, `ngfxe-images` reads its flash images, and `ngfxe-images-publish` writes a published folder.

Not to be confused with:

- the product catalog, the phones' facts in `src/product-catalog/`
  ([phones as data](phones-as-data.md#the-product-catalog));
- the catalogue, `ngfxe-catalogue`'s `CATALOGUE`, the code's table of what a build runs
  ([phones as data](phones-as-data.md#the-catalogue)).

## One envelope for every kind

Every entry has a common core that the apps can list, check and download without knowing its kind:

- an id;
- a kind and its major version (`flash-image/1`);
- a title;
- its files, with their sizes, SHA-256 and media types (and mirrors);
- a licence;
- when it was added;
- what it needs (`requires`: an ngfxe version, the products it is for);
- links to other entries;
- previews, tags and categories.

A `data` block holds what its kind defines.

- A reader skips an entry of a kind or a kind's major version it does not read, and says so. So a newer registry
  works with an older app, which shows less.
- Two entries with the same identity (their kind and the SHA-256 of their first file's content) are the same thing,
  whatever registry offers them.
- A large registry splits its entries into parts. The index names each part by SHA-256, and a reader fetches a part
  only when it may hold a kind the reader reads.

The reader reads the published example (`schemas/examples/registry.json`) whole, and the writer writes it back byte
for byte.

## Trust

Every file is checked against its size and SHA-256, and every part too, before anything is installed or shown.

ngfxe's registry is signed. Its publishing workflows sign each index over its exact bytes with Ed25519
(`ngfxe.sig/1`, a file beside the index). They sign with a private key held as a secret of their environments
(`NGFXE_REGISTRY_KEY`).

The programs carry two public keys (`ngfxe-signing`'s `src/keys.rs`): the current one and a backup. When the current
key is retired, the backup becomes the current one, which every program built before already trusts.

An index's `sequence` grows with each publication. The desktop app refuses a signed index older than the last it took
from that registry.

## The apps

### The web app

The web app reads one registry: the one its environment file names (`env.json`'s `registry`), asked with the site's
cookies; else ngfxe's own, `https://files.ngfxe.com/registry.json`. Its policy's `connect-src` names that registry's
origin and no other registry's.

ngfxe's production site names `registry.json` and its development site `registry-dev.json`. Both are read straight
from files.ngfxe.com, which answers those two sites' origins with CORS and credentials, and no other page's. So a web
app hosted elsewhere lists no flash images from it, and names a registry of its own. The desktop app and the command
line are no web pages and read it as they are. So does [the Android app](apps.md#the-pages-files), whose shell asks for
its page.

The web app checks no signature.

### The desktop app

The desktop app lists several registries, in the order the person keeps them (`registries.toml`). The data folder's
own `images/` folder, when it holds a published folder, comes before them and is always on. When `NGFXE_IMAGE_SERVER`
is set, the registry it names is the only one asked. The registries:

- ngfxe's own, first by default and asked nothing until the person turns it on. A banner over a model's list of
  flash images offers it, and *Settings › Registries…* changes it at any time. Its index must be signed by the keys
  built in.
- The ones the person adds in *Registries…* by their address (an index or its folder over HTTP(S), or a folder on
  this computer), with the public key its index is signed by, if they have it. Otherwise the first key it comes
  signed by is pinned, and one that comes unsigned is labelled so.

Their lists are merged. The same flash image (its die's SHA-256) from two registries is one row, and a download comes
from the first of them that answers. A registry that fails is skipped with a quiet line, and the list it gave last is
kept.

### The command line

The command line names its registry: `ngfxe images list|fetch --server ngfxe` for ngfxe's own, its signature
checked, or any other registry's URL or folder.

## Publishing

- `ngfxe factory publish --out DIR` writes a folder's unsigned `registry.json` (images judged by the one factory
  revision as `flash-image/1` entries) beside its `manifest.json`. Any static host can serve the folder. A die laid
  by a procedure of its own revision, such as the 6230's with its NOR and NAND or the 7610's, has a
  [`flash-image/2` entry](../formats/registry.md#flash-image2) in a separate part of the index. Omitting it from
  `manifest.json` lets older readers use the rest of the folder.
- For ngfxe's own registry, the images, dev and release workflows run xtask's
  `images catalogue --env dev|prod --files URL --index URL`. It writes each environment's offer and its signed index
  (`registry.json`, prod's and public; `registry-dev.json`, dev's).
- `cargo xtask registry check` holds the JSON Schema and the example to the reader. The web core's tests validate
  them with a JSON Schema validator.

## Hosting your own

Serve a published folder from any static host over HTTPS, with byte ranges, `no-cache` on the index and CORS for a
web app on another origin ([serving](../formats/registry.md#serving)).

A web app built and served by someone else names its registry in its `env.json`. Its `registry` is a URL, a folder, a
path on its own site, or `null` for none. That registry's origin joins the web app's `connect-src`
([the environment files](../guide/self-hosting.md#the-environment-files)).

A fork's workflows sign its registry with keys of its own. For that, `cargo xtask registry keys --repo ACCOUNT/NAME`:

- makes the pair and its backup;
- hands the current private key to that repository's Actions secret `NGFXE_REGISTRY_KEY`;
- writes both public keys into `ngfxe-signing`'s source, so the programs built from that tree trust them;
- shows the backup's private key once.

Flash images are Nokia's firmware. A registry of them is for yourself, or for a group whose right to them you know.

## The older manifest

An `ngfxe.images/1` manifest ([the format](../formats/images-manifest.md)) still reads, as an unsigned registry of
flash images. A reader takes a folder's `registry.json` first, then its `manifest.json`. The hosted offer's deploy
writes both side by side over the same files.

`env.json` names its registry with `registry` alone. An older file's `images` key names nothing, and such a file reads
ngfxe's public registry.
