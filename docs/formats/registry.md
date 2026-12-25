<!-- SPDX-License-Identifier: MPL-2.0 -->

# Registries: `ngfxe.registry/1`

A registry is a place the apps download content from. This page is its format, for whoever publishes a registry or
reads one.

A registry is:

- one JSON index at a URL, `registry.json` by convention;
- the files its entries name, each checked by SHA-256;
- optional parts;
- an optional signature.

Every kind of content shares one envelope. The apps read `flash-image/1` for a phone's whole flash memory, a
[die](../architecture/overview.md#words), and `flash-image/2` for a die laid by a factory procedure of its own revision,
with any other media it has.
[Registries](../architecture/registry.md) explains the format and how the apps use it.

Where it is read, written and described:

| What | Where |
|---|---|
| the envelope read and written, a signature checked | `ngfxe-registry` |
| the flash images read and fetched | `ngfxe-images` |
| the twin of the reader in the web app's core, held to the Rust by the cases `cargo xtask gen ts` writes | `src/emulator/libs/app/ngfxe-core/src/images/` |
| the JSON Schema ([2020-12](https://json-schema.org/draft/2020-12)) of the three documents (the index, a part, the signature), for any validator | `schemas/ngfxe.registry-1.schema.json` |
| an example: an index of nine flash images, their hashes made up | `schemas/examples/registry.json` |

`cargo xtask registry check` holds the schema and the example to the reader.

## The index

The index is JSON in UTF-8, at most 16 MiB. A field not marked optional is required, and `null` is the same as absent.
Unknown fields are ignored everywhere.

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

### The values

The words for a value:

- Short text is 1–80 characters, not only whitespace, with no control character.
- Plain text may also hold line feeds.
- A safe name is 1–80 of `A-Z a-z 0-9 . _ -`, starting with a letter or a digit.
- A SHA-256 is 64 lower-case hexadecimal digits.
- An integer is a JSON integer (`3`, never `3.0`).
- A URL is at most 2,048 bytes, and is one of two things:
  - a relative path, resolved against the document that holds it as a web page's links are. Its segments are of
    `A-Z a-z 0-9 . _ ~ + -` and are never empty, `.` or `..`. It has no leading `/`, no query and no fragment.
  - an absolute `http` or `https` URL with a host, in printable ASCII.

## Parts

A large registry splits its entries into parts, so an app fetches only what it reads.

- The index names each part as `{url, size, sha256}`, and optionally `title`, `kinds`, `products` and `count`.
- A reader fetches a part when its `kinds` name a kind it reads, or name none. It checks the part's size and SHA-256,
  then reads it.
- A part is `{"schema": "ngfxe.registry.part/1", "entries": […]}`, with an optional `updated`, at most 16 MiB. A
  part's own `parts` are not read.
- A part's relative paths resolve against the part.
- A registry has at most 256 parts and 100,000 entries in all. An id is unique across the index and its parts.

The index holds every part's SHA-256, and each document holds the SHA-256 of every file it names. So the index alone
stands for everything the registry serves.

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
| `requires` | `ngfxe` (optional), the oldest ngfxe that reads it (`X.Y.Z`), and `products`, up to 64 type designators it is for (`RH-20`; absent: any); optional |
| `links` | up to 32 `{rel, id, registry}`: `rel` of `[a-z][a-z0-9-]*`, at most 32 characters (`needs`, `replaces`, `related`); `id` an entry of this registry, or of the HTTPS index the optional `registry` names; optional |
| `data` | the kind's own fields, an object |

An entry's identity is its kind's name and the SHA-256 of its first file's content (of the unpacked bytes, when the
file is encoded). The same identity offered by two registries is one thing.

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
| `optional` | `true`: a reader that does not know its `role` may leave it out; `false` or absent: the entry needs it. A kind says whether its readers go by it ([`flash-image/2`](#flash-image2) does, `flash-image/1` does not) |

## `flash-image/1`

A `flash-image/1` entry is a die the factory made. Its fields are the facts of
[`ngfxe.images/1`](images-manifest.md#the-manifest), moved into the envelope:

| Where | Rule |
|---|---|
| `requires.products` | names one product or more (`ngfxe factory publish` writes the image's) |
| `files[0]` | role `image`: the die as one gzip member, `encoding` `gzip`, the member at most 64 MiB + 12 KiB, `unpacked` the die (1 byte to 64 MiB); its first place is the image's file, the others its mirrors |
| other files | at most one of role `stamp` (the factory's stamp, `ngfxe.factory.stamp/1`, served as it is, at most 1 MiB), and at most one [`profile`](#a-translators-profile) |
| `data` | `product`, `model`, `firmware`, `build`, `board`, `factory`, `machine_behaviour` (whole numbers from 1 to 2³² − 1), and optionally `firmware_date`, `board_title`, `hwid` (a string or `null`), `made`, each held to the manifest's rules |
| `description` | its first line is the image's notes |

`ngfxe factory publish` writes:

- the id `<build>-r<factory>-m<machine_behaviour>`;
- the title `model (product), V firmware`;
- the firmware as the version;
- the licence `NOASSERTION`;
- a notice that the firmware is Nokia's.

The index never says whether an image is the tested image of its firmware: the app knows each build's tested die.

## `flash-image/2`

A die laid by a factory procedure with a revision and a machine behaviour of its own (`dct4-tiku`, the 6230's;
`dct4-wd2`, the 7610's and the 6600's), with the other media it has, each file beside the first (`final.nand` beside
`final.nor`). It is everything `flash-image/1` is, and:

| Where | Rule |
|---|---|
| `files[0]` | role `image`: the first medium, as in `flash-image/1` |
| then 0 to 3 files | role `medium`: each other medium as one gzip member, with `unpacked`, the sizes held as the image's; `name` is its file beside the die, `final.` and 1 to 16 of `a-z 0-9`, never `final.nor`, each once |
| one file | role `stamp`, required: its `die.media` names exactly these media (the last part of each `slot`, its size and SHA-256), none where there are none |
| `data.procedure` | the factory's lay procedure that made it, a safe name |

Its files are required unless one says `optional`:

- A reader that does not know the `role` of a required file skips the entry, and names the role.
- A reader that does not know the `role` of a file marked `"optional": true` leaves that file out. It does not download it,
  and checks and installs the rest as if it were not listed.
- `profile` is always optional: an entry that marks one required is skipped, as by a reader that does not know it.
- `image`, `medium` and `stamp` are always required: an entry that marks one of them optional is skipped. What a die is
  laid from is never optional under another role either: the stamp names every medium, and a die that lacks one it names
  is not installed.

`data.factory` and `data.machine_behaviour` are that procedure's own revision and its phones' behaviour, and a reader
compares them with its own of the same procedure. The die goes to the reader's own factory revision's folder, whatever
`data.factory` says: that is where its factory keeps a die of that firmware, and another die there is kept until asked to
replace it. A die whose first medium is the entry's and whose other media are missing or wrong is half an install, and is
downloaded again.

It is a major of its own because a reader of `flash-image/1` judges every die by the one revision and behaviour of the
procedures without a pair of their own, and ignores every file whose role it does not know: it would take a die of
another procedure as one of another factory, and install a die without its other media. `ngfxe factory publish` lists these entries in a [part](#parts) of their own, whose
`kinds` name `flash-image/2` alone, named by its SHA-256 (`part-<sha256>.json`): a reader that does not read the kind never
asks for the part, and reads the index as it would without it. `manifest.json` never lists one.

## A translator's profile

A flash image of either kind may bring the [profile](../architecture/processors-and-dsp.md) of the translators that run
its phone: where the blocks of code are that a first start and a first call need. It is a file of role `profile`, marked
`"optional": true`: one gzip member with `unpacked`, at most 8 MiB unpacked. A reader puts it beside the die as
`dsp-xlat.xlp`, where the phone's sessions look for one.

It changes how soon a block is made, never what the phone does, so nothing of it can refuse an image:

- A profile that breaks a rule above is left out, as is one of two. The entry is read as if it had none.
- One that does not come, or whose size or SHA-256 is not the entry's, is left out after the download. The image is
  installed without it.
- The profile a phone's own sessions keep is read before it.

A reader that does not know the role leaves the file out: `flash-image/1` ignores it, and `flash-image/2` goes by its mark.

## Reading

A reader refuses a whole document, skips an entry, or drops a field, by what is wrong.

The whole document is refused when:

- it is more than 16 MiB;
- it is not JSON;
- it is not an object, or has no `schema`;
- its `schema` is of another family;
- its `schema` is of another major version (the refusal names both in words);
- `name`, `updated`, `sequence` or `entries` is missing or wrong;
- it has more than 256 parts or 100,000 entries.

A part is refused whole for the same reasons (a part has no `name` or `sequence`, and its `updated` is not checked),
or when its size or SHA-256 is not the index's. The rest of the registry is still read.

An entry is skipped, and the reader says so (`id: why`, or by its place, `entries[6]: …`), when it:

- breaks a rule;
- repeats an id;
- is of a kind, or of a kind's major version, this ngfxe does not read;
- needs a newer ngfxe (`requires.ngfxe`).

Some faults drop only the faulty piece:

- An optional field of the index or of an entry that is wrong is dropped.
- A list's broken items are dropped one by one, and then whatever passes the list's maximum.

In two places a wrong optional field is not dropped. In one of an entry's `files`, it refuses that file, and with it
the entry; a preview with one is only dropped from `previews`. In `flash-image/1`'s `data`, it refuses the entry.

A reader of a folder takes its `registry.json`. It takes the folder's `manifest.json` (`ngfxe.images/1`) only when the
index answers 404. `ngfxe factory publish --out` writes both.

## The signature

The signature is a file beside the index, at `<the index's URL>.sig` (`registry.json.sig`). If the URL has a query,
`.sig` goes before it. The file is JSON of at most 4 KiB:

| Field | Rule |
|---|---|
| `schema` | `ngfxe.sig/1` |
| `key` | the signer's Ed25519 public key, 64 lower-case hexadecimal digits |
| `signature` | Ed25519 ([RFC 8032](https://www.rfc-editor.org/rfc/rfc8032)) over the index's exact bytes, 128 lower-case hexadecimal digits |

A signature is trusted only by a key the reader already holds: built in, given or pinned. A reader that holds no key
for a registry checks the signature against the key the index itself names:

- ngfxe's registry (`https://files.ngfxe.com/registry.json`): its signature is required, by one of the two keys
  built into the programs (`ngfxe-signing`).
- Another registry, in the desktop app: its index is held to one key. That is the key given when the registry is
  added, or else the key `signing.key` names the first time the index comes signed, pinned once that signature holds.
  From then on every index must carry that key's signature, and changing keys means adding the registry again. Until
  a key is held, an unsigned index is read as unsigned.
- Another registry, on the command line: the signature is checked against the key its own index names, pinned
  nowhere. An unsigned index is read as unsigned.
- A `.sig` that no key can check (nothing pinned, no `signing.key`) refuses the index.
- The sequence: the desktop app refuses a signed index whose `sequence` is lower than the last one it took from
  that registry (an older index served again). The same sequence is the same index asked again.
- The web app checks no signature: it trusts the registry its environment names.

The index holds each part's SHA-256 and a part each of its files', so the signature covers every medium of every image.

`ngfxe factory publish` writes an unsigned index (without `signing`, and with no `parts` but the one for dies of a
procedure of its own); when you publish again into a folder
that held a signed one, remove the old `.sig` too, or readers refuse the folder.

## Serving

Caching:

| What | `Cache-Control` |
|---|---|
| the index and its signature | `no-cache`, with an `ETag` |
| parts and files named by their SHA-256 | `max-age=31536000, immutable` |
| the files `ngfxe factory publish --out` names by id | not immutable: they are replaced when an image is published again |

Files and requests:

- A `.gz` file is served as `application/gzip`, without `Content-Encoding`.
- Byte ranges are served: `Accept-Ranges`, and a `206` with `Content-Range`.
- `HEAD` answers as `GET` does, without the body.

For a web app on another origin, every answer carries CORS:

- `Access-Control-Allow-Origin`: `*` for a public registry. When the registry is asked with cookies, it is the app's
  origin, never `*`, with `Access-Control-Allow-Credentials: true`. The web app always asks the registry its
  `env.json` names with cookies. It asks without them only ngfxe's own registry, where its environment names none,
  and one its address names (`?images=`).
- `Content-Range`, `Content-Length`, `ETag` and `Accept-Ranges` are exposed.
- `Vary: Origin`.

The app's requests are a `GET` with at most `Range: bytes=N-`, so no preflight comes
([Fetch](https://fetch.spec.whatwg.org/)). A page served with cross-origin isolation reads such an answer as it is.
`Cross-Origin-Resource-Policy: cross-origin` lets the rest of a page load the files too.

## Versions

- A change that a /1 reader would misread is a new major version, which /1 readers refuse.
- An addition they may ignore keeps the version.
- A kind's major version is its own (`flash-image/2`). A registry may list the same content under two majors for a
  while, and a reader takes the one it reads.
