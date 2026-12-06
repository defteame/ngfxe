<!-- SPDX-License-Identifier: MPL-2.0 -->

# Registries: `ngfxe.registry/1`

The format of a registry, a place the apps download content from, for whoever publishes or reads one: one JSON
index at a URL (`registry.json` by convention), the files its entries name, each checked by SHA-256, optional parts,
and an optional signature. Every kind of content shares one envelope; `flash-image/1` (a phone's whole flash memory, a
[die](../architecture/overview.md#words)) is the kind the apps read today. Why it is so, and how the apps use it:
[registries](../architecture/registry.md).

`ngfxe-registry` reads and writes the envelope and checks a signature; `ngfxe-images` reads the flash images and
fetches them; the web app's core has a twin of the reader (`src/emulator/libs/app/ngfxe-core/src/images/`), held to the
Rust by the cases `cargo xtask gen ts` writes. The JSON Schema `schemas/ngfxe.registry-1.schema.json`
([2020-12](https://json-schema.org/draft/2020-12)) describes the three documents for any validator, and
`schemas/examples/registry.json` is an index of nine flash images (their hashes made up); `cargo xtask registry check`
holds both to the reader.

## The index

JSON in UTF-8, at most 16 MiB. A field not marked optional is required; `null` is the same as absent.

| Field | Rule |
|---|---|
| `schema` | `ngfxe.registry/1`: the family `ngfxe.registry/` and a major version; another major is refused before any other field is read |
| `name` | the registry's name as the apps show it ("From *name*, *host*"); short text |
| `description` | what it offers, plain text, at most 1,000 characters; optional |
| `publisher` | `name` (short text) and `url` (HTTPS, optional); optional |
| `homepage`, `terms` | HTTPS; optional |
| `takedown` | HTTPS, or `mailto:` (at most 320 bytes): where a rights holder asks for a file's removal; optional |
| `updated` | when the index was written, UTC `YYYY-MM-DDTHH:MM:SSZ` |
| `sequence` | a whole number, 1 to 2⁵³ − 1, higher at each publication (the publish time in seconds) |
| `producer` | `name` and `version` of the program that wrote it, both short text; optional |
| `signing` | `scheme` (`ed25519`) and `key` (the public key, 64 lower-case hexadecimal digits): the key the index says it is signed with; optional |
| `parts` | further documents of entries ([parts](#parts)); optional |
| `entries` | the [entries](#an-entry); may be empty |

Short text is 1–80 characters, not only whitespace, with no control character; plain text may also hold line
feeds; a safe name is 1–80 of `A-Z a-z 0-9 . _ -`, starting with a letter or a digit; a SHA-256 is 64
lower-case hexadecimal digits; integers are JSON integers (`3`, never `3.0`). A URL is a relative path, resolved
against the document that holds it as a web page's links are (segments of `A-Z a-z 0-9 . _ ~ + -`, never empty, `.`
or `..`; no leading `/`, no query, no fragment), or an absolute `http` or `https` URL with a host, in printable ASCII,
at most 2,048 bytes. Unknown fields are ignored everywhere.

## Parts

A large registry splits its entries into parts, so an app fetches only what it reads. The index names each part
`{url, size, sha256}` (and optionally `title`, `kinds`, `products`, `count`); a reader fetches a part when its `kinds`
name a kind it reads (or name none), checks its size and SHA-256, then reads it. A part is
`{"schema": "ngfxe.registry.part/1", "entries": […]}` (with an optional `updated`), at most 16 MiB; a part's own
`parts` are not read. A registry has at most 256 parts and 100,000 entries in all, and an id is unique across the index
and its parts. A part's relative paths resolve against the part. Since the index holds every part's SHA-256 and every
file's, the index alone stands for everything the registry serves.

## An entry

| Field | Rule |
|---|---|
| `id` | a safe name, unique in the registry |
| `kind` | the kind and its major version, `name/N` (a name of at most 40 characters, `N` 1–999): `flash-image/1` |
| `title` | short text |
| `version` | the content's own version, short text; optional unless its kind needs it |
| `description` | plain text, at most 4,000 characters; a list shows its first line; optional |
| `files` | 1–64 [files](#a-file), in the order its kind gives |
| `previews` | up to 8 pictures (PNG, WebP or JPEG, at most 2 MiB each, not encoded), each a [file](#a-file); optional |
| `licence` | an [SPDX licence expression](https://spdx.org/licenses/) (`LicenseRef-` names included; at most 200 characters, its grammar not checked), or `NOASSERTION` |
| `notice` | one line, at most 500 characters: whose it is, or the credit asked for; optional |
| `added`, `updated` | UTC; `updated` optional |
| `tags` | up to 16 words of `[a-z0-9-]`, not starting with `-`, at most 32 characters each; optional |
| `categories` | up to 8 paths of one to three such words (`ringtones/classic`); optional |
| `requires` | `ngfxe`, the oldest ngfxe that reads it (`X.Y.Z`), and `products`, up to 64 type designators it is for (`RH-20`; absent: any); optional |
| `links` | up to 32 `{rel, id, registry}`, `rel` a word of up to 32 characters (`needs`, `replaces`, `related`), of this registry or of the HTTPS index `registry` names; optional |
| `data` | the kind's own fields, an object |

Identity: an entry's kind's name and the SHA-256 of its first file's content (the unpacked bytes when it is
encoded). The same identity offered by two registries is one thing.

## A file

| Field | Rule |
|---|---|
| `role` | what the file is to its kind (`image`, `stamp`); `[a-z][a-z0-9-]*`, at most 32 characters |
| `name` | its name where it is installed, a safe name; optional |
| `path` | a relative URL, tried first; optional |
| `urls` | 1–8 URLs with the same bytes, tried in order after `path`; optional, but a file has `path` or `urls` |
| `size`, `sha256` | of the bytes as they come down; at most 1 GiB (each kind narrower) |
| `type` | its media type, lower case, no parameters (`application/gzip`) |
| `encoding` | `gzip`: one [RFC 1952](https://www.rfc-editor.org/rfc/rfc1952) member, unpacked after its check; optional |
| `unpacked` | `size` and `sha256` of the unpacked bytes; present exactly when `encoding` is |

## `flash-image/1`

A die the factory made, the facts of [`ngfxe.images/1`](images-manifest.md#the-manifest) moved into the envelope:

| Where | Rule |
|---|---|
| `requires.products` | names one product or more (`ngfxe factory publish` writes the image's) |
| `files[0]` | role `image`: the die as one gzip member, `encoding` `gzip`, the member at most 64 MiB + 12 KiB, `unpacked` the die (1 byte to 64 MiB); its first place is the image's file, the others its mirrors |
| other files | at most one of role `stamp` (the factory's stamp, `ngfxe.factory.stamp/1`, served as it is, at most 1 MiB) |
| `data` | `product`, `model`, `firmware`, `build`, `board`, `factory`, `machine_behaviour` (whole numbers from 1 to 2³² − 1), and optionally `firmware_date`, `board_title`, `hwid` (a string or `null`), `made`, each held to the manifest's rules |
| `description` | its first line is the image's notes |

`ngfxe factory publish` writes the id `<build>-r<factory>-m<machine_behaviour>`, the title `model (product), V
firmware`, the version the firmware, the licence `NOASSERTION` and a notice that the firmware is Nokia's. Whether an
image is the tested image of its firmware is never in the index: the app knows each build's tested die.

## Reading

- The whole document is refused for: more than 16 MiB; not JSON; not an object, or no `schema`; another family;
  another major version (in words naming both); `name`, `updated`, `sequence` or `entries` missing or wrong; more than
  256 parts or 100,000 entries. A part is refused whole for the same (a part has no `name` or `sequence`), or when its
  size or SHA-256 is not the index's; the rest of the registry is still read.
- An entry is skipped and said (`id: why`, or by its place, `entries[6]: …`) when it breaks a rule, repeats an id,
  is of a kind or a kind's major this ngfxe does not read, or needs a newer ngfxe (`requires.ngfxe`).
- What is dropped instead: an optional field of the index or of an entry that is wrong; a list's broken items, one
  by one, and then whatever passes the list's maximum. A wrong optional field of a file refuses that file, and with it
  the entry, as a wrong optional field of `flash-image/1`'s `data` does.
- A reader of a folder takes its `registry.json`, and its `manifest.json` (`ngfxe.images/1`) only when the index
  answers 404; `ngfxe factory publish --out` writes both.

## The signature

`<the index's URL>.sig` beside it (`registry.json.sig`; before a query, if the URL has one), JSON of at most 4 KiB:

| Field | Rule |
|---|---|
| `schema` | `ngfxe.sig/1` |
| `key` | the signer's Ed25519 public key, 64 lower-case hexadecimal digits |
| `signature` | Ed25519 ([RFC 8032](https://www.rfc-editor.org/rfc/rfc8032)) over the index's exact bytes, 128 lower-case hexadecimal digits |

A signature is checked against keys the reader trusts, never against the index's own word alone:

- ngfxe's registry (`https://files.ngfxe.com/registry.json`): its signature is required, by one of the two keys
  built into the programs (`ngfxe-signing`).
- Another registry, in the desktop app: the key is pinned when the registry is added (the one `signing.key`
  names, once its signature holds). From then on every index must carry that key's signature, and changing keys means
  adding the registry again; until a key is pinned, an unsigned index is read as unsigned.
- Another registry, on the command line: checked against the key its own index names, pinned nowhere; an
  unsigned index is read as unsigned.
- A `.sig` that no key can check (nothing pinned, no `signing.key`) refuses the index.
- The sequence: the desktop app refuses a signed index whose `sequence` is lower than the last one it took from
  that registry (an older index served again); the same sequence is the same index asked again.
- The web app checks no signature: it trusts the registry its environment names.

`ngfxe factory publish` writes an unsigned index (without `signing` or `parts`); when you publish again into a folder
that held a signed one, remove the old `.sig` too, or readers refuse the folder.

## Serving

- The index and its signature: `Cache-Control: no-cache` with an `ETag`. Parts and files named by their SHA-256:
  `max-age=31536000, immutable`. The files `ngfxe factory publish --out` names by id are replaced when an image is
  published again, so they are not immutable.
- `.gz` as `application/gzip` without `Content-Encoding`; byte ranges (`Accept-Ranges`, a `206` with
  `Content-Range`); `HEAD` as `GET` without the body.
- For a web app on another origin, CORS on every answer: `Access-Control-Allow-Origin` (`*` for a public registry;
  the app's origin, never `*`, with `Access-Control-Allow-Credentials: true` when it is asked with cookies), exposing
  `Content-Range`, `Content-Length`, `ETag` and `Accept-Ranges`, and `Vary: Origin`. The app's requests are a `GET`
  with at most `Range: bytes=N-`, so no preflight comes ([Fetch](https://fetch.spec.whatwg.org/)). A page served with
  cross-origin isolation reads such an answer as it is; `Cross-Origin-Resource-Policy: cross-origin` lets the rest of a
  page load the files too.

## Versions

A change that a /1 reader would misread is a new major version, which /1 readers refuse; an addition they may ignore
keeps the version. A kind's major is its own (`flash-image/2`): a registry may list the same content under two majors
for a while, and a reader takes the one it reads.
