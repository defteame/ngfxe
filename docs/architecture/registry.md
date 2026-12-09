<!-- SPDX-License-Identifier: MPL-2.0 -->

# Registries

A registry is a place the apps download content from: one JSON index at a URL, listing entries, each with its files and
their SHA-256, and signed beside it. The content is flash images (a phone's whole flash memory in one file, a
[die](overview.md#words)); the index is built to list other kinds of content too, from ngfxe's registry or from
anyone's. The format, field by field: [`ngfxe.registry/1`](../formats/registry.md). The code: `ngfxe-registry` reads and
writes the index, `ngfxe-images` reads its flash images, and `ngfxe-images-publish` writes a published folder.

Not to be confused with the product catalog ([phones as data](phones-as-data.md#the-product-catalog), the phones'
facts in `src/product-catalog/`) or the catalogue (`ngfxe-catalogue`'s `CATALOGUE`,
[phones as data](phones-as-data.md#the-catalogue), the code's table of what a build runs).

## One envelope for every kind

Every entry has a common core that the apps can list, check and download without knowing its kind: an id, a kind and
its major version (`flash-image/1`), a title, its files with their sizes, SHA-256 and media types (and mirrors), a
licence, when it was added, what it needs (`requires`: an ngfxe version, the products it is for), links to other
entries, previews, tags and categories. A `data` block holds what its kind defines.

- A reader skips, and says so, an entry of a kind or a kind's major version it does not read, so a newer registry
  works with an older app, which shows less.
- Two entries with the same identity (their kind and the SHA-256 of their first file's content) are the same thing,
  whatever registry offers them.
- A large registry splits its entries into parts, which the index names by SHA-256 and a reader fetches only when they
  may hold a kind it reads.

The published example (`schemas/examples/registry.json`) is read whole by the reader and written back byte for byte
by the writer.

## Trust

Every file is checked against its size and SHA-256, and every part too, before anything is installed or shown.

ngfxe's registry is signed: its publishing workflows sign each index over its exact bytes with Ed25519
(`ngfxe.sig/1`, a file beside the index), with a private key held as a secret of their environments
(`NGFXE_REGISTRY_KEY`). The programs carry two public keys (`ngfxe-signing`'s `src/keys.rs`): the current one and a
backup. When the current key is retired, the backup becomes the current one, which every program built before already
trusts. An index's `sequence` grows with each publication, and a reader refuses a signed index older than the last it
took from that registry.

## The apps

- The web app reads one registry: the one its environment file names (`env.json`'s `registry`), asked with the
  site's cookies; else ngfxe's own, `https://files.ngfxe.com/registry.json`. Its policy's `connect-src` names that
  registry's origin and no other registry's. ngfxe's production site names `registry.json` and its development site
  `registry-dev.json`, both read straight from files.ngfxe.com, which answers those two sites' origins with CORS and
  credentials, and no other page's. So a web app hosted elsewhere lists no flash images from it, and names a registry
  of its own. The desktop app and the command line are no web pages and read it as they are. The web app checks no
  signature.
- The desktop app lists several registries, in the order the person keeps them (`registries.toml`), after the
  data folder's own `images/` folder, which is always asked first:
  - ngfxe's own, first by default and asked nothing until the person turns it on: a banner over a model's list of
    flash images offers it, and *Settings › Registries…* changes it at any time. Its index must be signed by the keys
    built in.
  - The ones the person adds in *Registries…* by their address (an index or its folder over HTTP(S), or a folder
    on this computer), with the public key its index is signed by, if they have it; otherwise the first key it comes
    signed by is pinned, and one that comes unsigned is labelled so.
  - Their lists merged: the same flash image (its die's SHA-256) from two registries is one row, and a download
    comes from the first of them that answers. A registry that fails is skipped with a quiet line, and the list it gave
    last is kept.
- The command line names its registry: `ngfxe images list|fetch --server ngfxe` for ngfxe's own, its signature
  checked, or any other registry's URL or folder.

## Publishing

- `ngfxe factory publish --out DIR` writes a folder's `registry.json` (its images as `flash-image/1` entries,
  unsigned) beside its `manifest.json`; the folder can be served as it is from any static host.
- ngfxe's own: the images, dev and release workflows run `cargo xtask images catalogue --env dev|prod`, which writes
  each environment's offer and its signed index (`registry.json`, prod's and public; `registry-dev.json`, dev's).
- `cargo xtask registry check` holds the JSON Schema and the example to the reader; the web core's tests validate them
  with a JSON Schema validator.

## Hosting your own

Serve a published folder from any static host over HTTPS, with byte ranges, `no-cache` on the index and CORS for a web
app on another origin ([serving](../formats/registry.md#serving)). A web app built and served by someone else names its
registry in its `env.json` (`registry`: a URL, a folder, a path on its own site, or `null` for none), and that origin
joins its `connect-src` ([the environment files](../guide/self-hosting.md#the-environment-files)).

A fork's workflows sign its registry with keys of its own: `cargo xtask registry keys --repo ACCOUNT/NAME` makes the
pair and its backup, hands the current private key to that repository's Actions secret `NGFXE_REGISTRY_KEY`, writes
both public keys into `ngfxe-signing`'s source (so the programs built from that tree trust them) and shows the
backup's private key once. Flash images are Nokia's firmware: a registry of them is for yourself, or for a group whose
right to them you know.

## The older manifest

An `ngfxe.images/1` manifest ([the format](../formats/images-manifest.md)) still reads, as an unsigned registry of
flash images: a reader takes a folder's `registry.json` first, then its `manifest.json`. The hosted offer's deploy
writes both side by side over the same files. `env.json` names its registry with `registry` alone: an older file's
`images` key names nothing, and such a file reads ngfxe's public registry.
