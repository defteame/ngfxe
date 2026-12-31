<!-- SPDX-License-Identifier: MPL-2.0 -->

# Flash images for download: `ngfxe.images/1`

This page is the format of a folder of pre-built flash images that ngfxe downloads, for whoever publishes such a
folder or reads one.

A flash image is a [die](../architecture/overview.md#words), a phone's whole flash memory as ngfxe's factory makes it
from a firmware package. A reader downloads it, checks every byte against the manifest, and installs it in its die
cache where its own factory would have put it.

The manifest holds no firmware byte, but the images are firmware. Serve them only where you may.

The folder's [registry index](registry.md) (`registry.json`, `ngfxe.registry/1`) lists the same images as
`flash-image/1` entries. Readers take it first. `manifest.json` is the older, unsigned form of the same list, read when
a folder has no index.

Where the folder is read and written:

| What | Where |
|---|---|
| the index and the manifest read, the images fetched | `ngfxe-images` |
| the folder written | `ngfxe-images-publish` |
| the twin of the reader in the web app's core, held to the Rust by the cases `cargo xtask gen ts` writes | `src/emulator/libs/app/ngfxe-core/src/images/` |

A manifest's images have one medium each and are judged by the one factory revision. A die of a procedure of its own
revision (the 6230's, with a NAND beside its NOR; the 7610's) is listed in the registry index alone, as
[`flash-image/2`](registry.md#flash-image2): a reader of this format would judge it by the wrong revision, or install it
without the rest.

## The published folder

```text
registry.json         the registry index (ngfxe.registry/1)
manifest.json         the manifest (ngfxe.images/1)
<id>.nor.gz           each image: its die as one gzip member (RFC 1952)
<id>.stamp.json       each image: the factory's stamp of its die (ngfxe.factory.stamp/1)
<id>.nand.gz          an image of more than one medium: each other medium as one gzip member, by its name
<id>.xlp.gz           an image that brings a translator's profile: the profile as one gzip member
part-<sha256>.json    the index's part that lists those images; only where there are any
```

`ngfxe factory publish --out DIR` writes the folder, adding to what is there:

- An image published again replaces its entry by `id`.
- An entry is dropped when its files are gone or their size has changed. An entry whose files are absolute URLs is
  kept.

The [profile](registry.md#a-translators-profile) is the file `dsp-xlat.xlp` beside the die in the factory's cache. Only
the images of a WD2 phone and of a phone with an application engine bring one. Where there is none
[the factory makes it](../architecture/phones-as-data.md#the-factory), but not with `--no-build`. An image is published
without one that cannot be made. With `--require-profile` it fails instead, and `--upload` then sends nothing; the
images' build server publishes that way.

Each file is written whole through a rename. The members, stamps and profiles come first, then `manifest.json`, the
index part if present and finally `registry.json`.

Members get the gzip header `1F 8B 08 00 00 00 00 00 02 FF` and DEFLATE at level 9 by
[miniz_oxide](https://crates.io/crates/miniz_oxide), so they reproduce byte for byte with that implementation only.

A `manifest.json` that does not read, or is of another major version, is refused, never overwritten. So is a folder in
a git work tree.

## The manifest

The manifest is JSON in UTF-8, at most 16 MiB. It is written deterministically:

- fields in the order below;
- images sorted by `id`;
- two-space indentation;
- a trailing newline.

| Field | Type | Rule |
|---|---|---|
| `schema` | string | `ngfxe.images/1`: the family `ngfxe.images/` and a major version |
| `made` | string | when the manifest was written, UTC `YYYY-MM-DDTHH:MM:SSZ`; not checked |
| `producer` | object | `name` and `version` (strings) of the program that wrote it; not checked |
| `images` | array | the entries below |

Each entry:

| Field | Type | Rule |
|---|---|---|
| `id` | string | a safe name, unique in the manifest; the publisher writes `<build>-r<factory>-m<machine_behaviour>`, which the reader does not check |
| `build` | string | the factory's build, the die cache's folder; a safe name |
| `product` | string | the type designator in the image's identity block (`RH-20`); short text |
| `model` | string | the marketing name from the device catalogue; short text |
| `firmware` | string | the MCU software version as the identity block spells it; short text |
| `firmware_date` | string | the identity block's date; optional |
| `board` | string | the board (hardware revision) the machine resolves the image to; short text |
| `board_title` | string | the board's title from the catalogue; optional |
| `hwid` | string or `null` | the board's HWID, `first` or `first..last` as the publisher writes it (not checked); short text of at most 32 characters; optional |
| `factory` | integer | the factory revision that made the die (the cache's `r<N>`), 1 to 2³² − 1 |
| `machine_behaviour` | integer | the version of the machine's behaviour that made the die, 1 to 2³² − 1 |
| `made` | string | when the die was made, UTC; required, may be empty |
| `image` | object | the die: `size` (1 byte to 64 MiB) and `sha256` |
| `file` | object | the member: `url`, `encoding` (`gzip`, the only one in /1), `size` (1 byte to 64 MiB + 12 KiB) and `sha256`, all of the bytes as they come down |
| `stamp` | object | the stamp: `url`, `size` (1 byte to 1 MiB), `sha256`; its `encoding` absent or `null`; optional |
| `notes` | string | one line shown beside the image: short text of at most 500 characters; optional |

An optional field may be absent or `null`, and an absent `firmware_date` or `board_title` reads as empty. Unknown
fields are ignored.

### The values

The words for a value:

- A safe name is 1–80 of `A-Z a-z 0-9 . _ -`, starting with a letter or a digit.
- Short text is 1–80 characters (Unicode scalar values), not only whitespace. It has no control character (Unicode
  category Cc). `firmware_date`, `board_title` and `made` are empty or such text of at most 200 characters.
- A `sha256` is 64 lower-case hexadecimal digits.
- An integer is a JSON integer (`3`, never `3.0`). The web app cannot tell the two apart and reads `3.0` as 3.
- A `url` is at most 2,048 bytes, and is one of two things:
  - a relative path, resolved against the manifest's location as a web page's links are. Its segments are made of
    `A-Z a-z 0-9 . _ ~ + -` and are never empty, `.` or `..`. It has no leading `/`, no `\`, no query and no fragment.
  - an absolute `http` or `https` URL with a host, in printable ASCII other than the space.

### Reading

A reader refuses, at the first failure:

- more than 16 MiB;
- not JSON;
- no string `schema`;
- a `schema` outside the family or without a major version;
- another major version, before any other field is read, naming both;
- a field missing or of another type;
- then, entry by entry, one that breaks a rule above or repeats an earlier `id`.

Only `notes` never refuses. Notes that are not short text of at most 500 characters are dropped.

### A sample

Synthetic, with a few objects folded onto one line:

```json
{
  "schema": "ngfxe.images/1",
  "made": "2001-01-01T18:29:26Z",
  "producer": { "name": "ngfxe", "version": "0.1.0" },
  "images": [
    {
      "id": "ab12-0100-r3-m2",
      "build": "ab12-0100",
      "product": "AB-12",
      "model": "Test Phone",
      "firmware": "01.00",
      "firmware_date": "01-01-01",
      "board": "ab12-0100",
      "board_title": "Test Phone (AB-12), HWID 0100",
      "hwid": "0100",
      "factory": 3,
      "machine_behaviour": 2,
      "made": "2001-01-01T17:48:07Z",
      "image": { "size": 16777216, "sha256": "5f2b1c0e9d8a7b6c5d4e3f2a1b0c9d8e7f6a5b4c3d2e1f0a9b8c7d6e5f4a3b2c" },
      "file": {
        "url": "ab12-0100-r3-m2.nor.gz",
        "encoding": "gzip",
        "size": 6143624,
        "sha256": "0a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f9"
      },
      "stamp": {
        "url": "ab12-0100-r3-m2.stamp.json",
        "size": 3087,
        "sha256": "9f8e7d6c5b4a39281706f5e4d3c2b1a09f8e7d6c5b4a39281706f5e4d3c2b1a0"
      }
    }
  ]
}
```

### The stamp

The stamp is JSON whose `schema` is `ngfxe.factory.stamp/1`. A reader requires these fields of the stamp to equal the
entry's:

| The stamp's | The entry's |
|---|---|
| `build` | `build` |
| `key.factory` | `factory` |
| `key.machine` | `machine_behaviour` |
| `die.image.size` | `image.size` |
| `die.image.sha256` | `image.sha256` |

Its other fields are the factory's.

## Fetching

Every reader ([the commands](../guide/running-ngfxe.md#registry), the apps) takes these steps, and installs nothing
unless every check holds:

1. The server is one of these:
   - An HTTP or HTTPS URL of a folder. `registry.json` is added, and `manifest.json` is tried when that answers 404.
   - An HTTP or HTTPS URL of a `.json` document.
   - A local folder or `.json` document: a path or a `file://` URL. The web app takes only an HTTP or HTTPS URL.
2. An image fits when this ngfxe's factory revision and machine behaviour made it. One of another factory revision
   goes to its own `r<N>` folder. One of another machine behaviour runs, though this ngfxe would make it differently.
3. The cache holds a die at `<dies>/<build>/r<factory>/final.nor`, its `stamp.json` beside it. The same die (by
   SHA-256) needs nothing. Every reader keeps another die of the build unless asked to replace it.
4. The download goes to `<dies>/.partial/<id>.nor.gz.part`, and is never read past the entry's `file.size`. The
   native reader asks `Accept-Encoding: identity`.
   - A partial file resumes with `Range: bytes=N-`: a `206` must start at byte N, a `200` starts again, a `416` or a
     wrong start removes the part. The web app also takes a `206` whose `Content-Range` it cannot read when its
     `Content-Length` is the entry's `file.size` less N.
   - A transfer failure or a `5xx` gets up to three attempts. The native reader makes a single attempt when the
     connection is refused. The web app makes one when a download from the page's own origin is redirected to a store
     that does not let the page read it.
5. The checks:
   - the member's size and SHA-256 (`file`);
   - one gzip member:
     - `1F 8B`, method 8, no reserved flag bit;
     - optional header fields skipped, but a header CRC-16 verified when present;
     - the DEFLATE stream ending exactly at the trailer;
     - the trailer's length at most `image.size`, and its length and CRC-32 the output's;
   - the die's size and SHA-256 (`image`);
   - the stamp's size and SHA-256 (`stamp`), and its fields, as said [above](#the-stamp).

   The native reader takes a local file as the die itself, without the member's checks, when what it reads has the
   die's size and SHA-256 and not the member's size.

   A downloaded file that fails is removed.
6. The native install: the old stamp removed, then the die and the stamp each written whole through a rename, never in
   a git work tree. The web app stores the die and the stamp through its own import, where an old stamp is replaced
   only by a new one.

Notes:

- A browser keeps the part in its origin-private file system, or in memory where it has no synchronous access handles,
  and needs HTTPS or the loopback.
- The hashes guard every byte but do not authenticate the server. Use one you trust, over HTTPS, or a signed registry
  index ([the signature](registry.md#the-signature)).

## Serving

Serve the folder as it is, as [a registry is served](registry.md#serving), with `.json` as `application/json`. Name
the server's origin in the page's `connect-src`.

A server the app's environment names (`env.json`'s `registry`) is asked with the site's cookies. So the access code's
cookie, set for the site's domain (`gate.domain`), reaches a server behind the same gate on another host of that
domain. Answer such a request with `Access-Control-Allow-Origin` set to the page's origin, never `*`, and
`Access-Control-Allow-Credentials: true`.

## The object store

The factory sends images with multiple flash memories through a folder and the checked `--from` step below. Every medium
has its own gzip member. Publication directly from the cache (`ngfxe factory publish --s3 URL --index URL`)
takes images of one medium. Neither route writes a public `registry.json` or `manifest.json`. The deploy
makes those from the index.

- The store is addressed path-style (`http(s)://ENDPOINT/BUCKET`, and the index `http(s)://ENDPOINT/BUCKET/PREFIX`).
- Requests are signed with
  [AWS Signature Version 4](https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-authenticating-requests.html).
- The key comes from `NGFXE_S3_ACCESS_KEY_ID` and `NGFXE_S3_SECRET_ACCESS_KEY` (or
  `NGFXE_S3_SECRET_ACCESS_KEY_FILE`), never from a flag.
- The region comes from `--region`, else `NGFXE_S3_REGION`, else `auto`.
- `--dry-run` says what would be written.

Each member and stamp is written once, under its own SHA-256 (`files/<sha256>.nor.gz`,
`files/<sha256>.nand.gz`, `files/<sha256>.stamp.json`), as immutable. A key that holds other bytes fails that image.

Then comes an index entry, `<id>.json` under the index. It gives the image with each file named by its key.
An existing entry must name the same die, including every other medium, and is never rewritten.

A profile's member goes to `files/<sha256>.xlp.gz`, and an entry of its own, `<id>.profile.json`, names it beside
the image's. The image's entry says nothing of it, so a later profile can replace an earlier one's entry while the
image stays as it is. A profile that is missing or does not check is left out with a note, and the image is
published.

ngfxe's own `images` workflow makes a profile again when it is started by hand with the builds named in its input
`profiles`. It refuses a build whose image is not in the index yet. A dry run of the publish comes first, and the
workflow stops there if anything but those profiles and the stamps of their making would be written.

Only images of one medium appear in the `ngfxe.images/1` offer. The signed registry's index names a
[part](registry.md#flash-image2) for images with several media where the environment offers any. The part
is written before the index and named by its SHA-256.

### Presigned links

A machine without the store's key uploads through presigned links. To publish that way:

1. `ngfxe factory presign --s3 URL --out FILE` writes an `ngfxe.links/1` file. It also takes `--get`,
   `--expires SECONDS` (default 3600, at most a week), `--name NAME` and `--region`.
2. `ngfxe factory publish --out DIR --upload LINKS` sends every member, stamp and profile through its own link. The
   last link, `manifest.json`, carries the folder's manifest when all images have one medium. For a batch
   with several media it carries a self-contained `ngfxe.registry/1` index in private staging. The folder
   stays unchanged. The set of links must match the batch exactly, but for the link of a profile an image came
   without.
3. The machine with the key publishes from that staging with `--s3 … --index … --from DIR|URL`. It checks the
   board's expected media, the stamp, and the packed and unpacked bytes of each member. It holds the main
   image to the build's recorded hash and reconstructs the complete entry before publishing it.

The fields of an `ngfxe.links/1` file:

| Field | Rule |
|---|---|
| `schema` | `ngfxe.links/1` |
| `method` | `PUT` or `GET` |
| `until` | when the links stop working, UTC `YYYY-MM-DDTHH:MM:SSZ`, at most a week after they were made |
| `links` | an object from safe file names to URLs |

Any other field is refused. A link is a credential. Never log it.

## Versions

- A change that a /1 reader would misread (a field's meaning, a new `encoding`, a new required field) is a new major
  version, which /1 readers refuse.
- An addition they may ignore keeps the version.
