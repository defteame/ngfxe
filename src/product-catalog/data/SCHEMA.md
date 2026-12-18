<!-- SPDX-License-Identifier: MPL-2.0 -->

# The catalog's schema

The rules for the catalog's YAML files, for writing or reviewing a product folder. `cargo catalog check` holds every
file to them and fails on any finding; `cargo catalog gen` writes [the key tables](#the-keys) below from the tool's
`schema.rs`, so the tables are exactly what it accepts. `gen` also writes them as TypeScript
for the catalog browser.

**This is schema 7.** Every file carries `schema: 7`, and the tool reads no other version.

| File | What it holds | What `gen` writes in it |
|---|---|---|
| `<generation>/<model>-<designator>/facts.yaml` | a product type's facts: its summary, account, specification, pictures, identity, silicon, memory, parts, boards, firmware, hardware, open questions and sources | nine keys of the summary ([The summary](#the-summary)) |
| `<generation>/<model>-<designator>/builds.yaml` | its firmware builds: digests, names and numbers | — |
| `hardware.yaml` | the hardware inventory: the families, the nodes, the kinds of part, and one item per chip, part or class | each item's `products` |
| `corrections.yaml` | what the catalog corrects in the record that no product folder holds | — |
| `sources.yaml` | the sources every statement cites by id: the public ones, and the catalog's own unpublished measurements and records, each said as such | — |
| `index.yaml` | every product type's summary and what is derived of it | all of it |

`gen` also writes every file back in its [canonical form](#the-yaml). **The record**, in these pages, is the earlier
work the catalog started from (the `prior:` sources): a manifest of the DCT-4 firmware library, a hardware matrix read
from Nokia's parts lists, and earlier surveys. The catalog keeps the record's statements as they were and states its
corrections beside them.

## The folders

A product type's folder is `<generation>/<model>-<designator>/`.

- **The generation is the firmware's image platform**, `dct3`, `dct4` or `bb5`, as the firmware census classifies a
  package (`census:<generation> image platform`). It never changes for a product, and it is known from the package
  alone, before any silicon is identified. A product type is filed where its images put it, not where a library holds
  it: the DCT-4 phones in the BB5 and DCT-3 libraries are under `dct4/`, and the five Juno phones, whose packages are
  BB5 containers, are under `bb5/`. A product type of no platform the census reads (a flat image with no container, a
  pre-DCT-3 image, an accessory's firmware) has no folder: it is a row of `corrections.yaml` (`other_platforms`),
  listed under [Corrections to the record](README.md#corrections-to-the-record).
- **The family is a field** (`summary.family`), not a folder: it is read from the silicon, and it is `unknown` until an
  image or a document names it. Families and nodes are rows of `hardware.yaml`. The families are `mad` (DCT-3), `upp`,
  `wd2`, `tiku` (DCT-4), `rap` and `juno` (BB5); the nodes are the families' own and `omap1`, `da250`, `omap2`,
  `nomadik`, `elan` and `mu4`.
- **A node is named for its SoC line or part** (`upp`, `rap`, `omap1`, `da250`), or for a second processor a document
  names (`elan`, the 9110's PDA side; `mu4`, the 5510's UI module). A phone with two nodes has one family, its cellular
  node's, and `summary.nodes` lists its nodes, the cellular one first.
- **Nokia's label is a field** (`identity.label`): "DCT4", "DCT4.5", "DCT3.5", "BB5.0" as the documents print them.
  It does not follow the silicon (Nokia's manuals print "DCT4.5" for TIKU phones and for UPP8M phones with a late
  PMIC), so there is no `dct4.5/` folder.
- **The folder's name** is the model, then the designator, in lower case: the model's letters and digits with `-` for
  any other run of characters (`2220-slide`, `n-gage-qd`), then the designator's letters and digits (`RH-12` →
  `rh12`). The tool refuses a folder whose name does not follow `summary.model` and `summary.designator`, and a
  designator or alias that two folders hold. The designator is the key; its other spellings are `summary.aliases`.
- **A folder holds** `facts.yaml` and `builds.yaml`, nothing else; its pictures are in ngfxe-assets
  ([the pictures](#the-pictures)). The catalog browser shows
  a product type, and a link to one goes to its `facts.yaml`.

## The YAML

The files are YAML 1.2, in a subset that any YAML reader understands and that the tool reads without a library:

- block mappings and block sequences only, two spaces a level, a sequence one level below its key;
- keys of lower-case letters, digits and `_`, starting with a letter;
- **every string double-quoted**, so that a version (`"05.50"`), a designator or a word like `no` is never misread,
  with `\\` and `\"` its only escapes; integers, `null`, `true` and `false` plain; an empty list `[]`;
- no comment (a remark goes in a `note`), no anchor, tag, tab or other flow collection;
- **one multi-line form, for a paragraph**: a folded block with strip chomping, `value: >-`, its lines two spaces
  deeper than its key, none blank, none indented further and none over **120 columns**, read as its lines joined by
  one space.

```yaml
value: >-
  The Nokia 6220 was a bar phone for people who work on the move, launched by Nokia on 11 March 2003. Nokia built its
  case around EDGE packet data, …
```

**One canonical form**, written by `gen` and required by `check`: the keys in the schema's order, an optional key that
is `null` left out, a blank line before each top-level block, a paragraph wrapped greedily at 120 columns. A paragraph
may be given as one quoted line; `gen` writes it back as a block.

## A fact

Every key of the sections `about`, `spec`, `identity`, `silicon`, `memory`, `parts`, `boards` and `firmware` holds a
**fact**, one statement (except a section's `same_as`, and `about.notable`, a list of facts):

```yaml
pmic:
  value: "UEMK_EDGE (WDENA, TO25, TFBGA168), D200, code 4370959"
  evidence: "[C:fw]"
  source: "prior:matrix: 02-rh20-parts p. 10"
```

- `value` is the statement in words and numbers: part names, order codes, markings, sizes, signal names. A short
  identifier a document prints is a fact; its sentences are not, and none is copied.
- `evidence` is its tag (below).
- `source` says where it was read ([Sources](#sources)).
- `note` holds the reasoning of a derived value, what an unknown is about, or a remark.
- **An unknown is `value: null` with `evidence: "[U]"`**, and its `note` says what is unknown or where it was looked
  for. A required cell that nothing has filled is unknown too: nothing is left out silently.

| Tag | Means |
|---|---|
| `[C:fw]` | read in a Nokia document or in the firmware |
| `[C:hw]` | measured on a real phone |
| `[C:run]` | shown by a run of ngfxe or its tools |
| `[C]` | the record's (`prior:` sources) |
| `[D]` | derived: the reasoning is in `note` |
| `[S]` | supposed |
| `[R]` | read in a source whose licence allows facts only |
| `[W]` | read on the public web |
| `[U]` | unknown |

A statement that mixes evidence (a fact with an unknown part, a reading with a derived half) lists its distinct tags in
order, one space apart (`"[D] [U]"`), and keeps each tag inline in `value` where it applies.

**A cell with more than one statement is a list of facts**, in the order they were read (one statement is a mapping,
never a list of one):

```yaml
main_asic:
  - value: "UPP8M V3.5 F751542I UBGA144 C035, D400, 4375019 (PWB 1bj_09 and 1bj_11)"
    evidence: "[C:fw]"
    source: "doc:rh30/L3 L4 Issue 2 2004-11 RH-30 RH-31/02-rh30-parts p. 11, p. 24"
  - value: "from HWID 1606: UPP8M V4.2E F761806 C027 UBGA144, 4377013, with MCU SW 5.29/5.31"
    evidence: "[C:fw]"
    source: "doc:rh30/Service Bulletins/New HWID version 1606 p. 1"
```

A list is never reduced to one value. It keeps further statements on the subject, alternatives by hardware id, and
readings that disagree: two documents, a document and the record, a document and an image. Where statements
**conflict**, `open_questions.conflicts` names the conflict too ([Conflicts and questions](#conflicts-and-questions)).

## A date

`identity.announced` is the day Nokia made the phone public (its press release or its launch event), and
`identity.released` when it first went on sale or began shipping. **A date is as precise as its source, and its form
is its precision**: a day (`"2003-06-17"`), a month (`"2003-06"`), a quarter (`"2003-Q2"`) or a year (`"2003"`),
from 1990 to 2015, never filled in beyond what the source says. It stands for every day it can mean (`2003-Q2` is
1 April to 30 June 2003), and it is compared so: a release in `2003-Q1` is not before an announcement of `2003-03-11`.

```yaml
announced:
  value: "2003-10-28"
  evidence: "[W]"
  source: "http://press.nokia.com/PR/200310/922392_5.html (…), read 2026-10-10"
  note: "Nokia's release: 'Nokia introduced … the Nokia 6230 phone' (Nokia Mobile Internet Conference, Nice); …"
released:
  value: "2004-Q1"
  evidence: "[W]"
  source: "http://press.nokia.com/PR/200404/941736_5.html (…), read 2026-10-10"
  note: "Nokia's report: 'In the first quarter, Mobile Phones started shipping … the Nokia 6230'"
```

- **The first statement is the one published**, and the summary holds its value (`summary.announced`,
  `summary.released`). A further statement is another source, agreeing or not; where they disagree, the first one's
  note says why it is the one published, and the disagreement stays in the cell, not in `open_questions`.
- **Read on the web** (`[W]`): `source` gives the address, the Internet Archive's capture in brackets where the page
  survives only there, and the day it was read (`read YYYY-MM-DD`); `note` gives the source's few words that carry the
  date, a release's market and what an announcement expected. **An expected date is no release**: it stays in the
  announcement's note until a source says shipping began. A source that says a phone is already on sale, without when
  it started, gives an upper bound, which stays in a note.
- **Inherited** (`[D]`): a variant with no date of its own (a band version, a regional twin, a later type of the same
  phone) takes its model's, as the cell's one statement, with `source: "the catalog: <designator>"`. The product type
  it names publishes the same value as its own: no chains.
- **Unknown** (`[U]`): `value: null`, and a note of where it was looked for.
- A release wholly before its announcement fails unless its note begins `before the announcement:` and says why (a
  phone sold in one market before it was announced in another).
- `identity.dates` keeps the service documents' issue dates; the launch is the two cells' alone.

`index.yaml` adds `announced_from` and `released_from`, the first day each value can mean, which sorts as text
(`2003-Q3` would sort after `2003-12`).

## The account and the specification

Before the engineering cells, each product type has the parts a person reads first:

- **`about`**, its account in the catalog's own words: `overview` (what the phone was), `lineup`, `design`, `inside`
  (what the catalog knows of its insides, citing its own cells), `reception` and `after`, each a fact whose value is
  **a paragraph**; and `notable`, a list of short facts (a first, an oddity, a number), never `[U]`, empty where none
  is known.
- **`spec`**, its specification: `form_factor`, `dimensions`, `weight`, `display`, `battery`, `endurance`, `camera`,
  `memory`, `connectivity`, `media`, `colours`, `price`, `market`, `line`, `predecessor`, `successor`, `sales` and
  `sales_package`, each a fact; and `side_keys`, where a source says where the keys on its sides are.

Every cell but `side_keys` is required (a variant may show its model's instead, below) and holds `[U]` until it is
written: [the coverage](README.md#coverage) counts what is left.

```yaml
about:
  overview:
    value: >-
      The Nokia 6220 was a bar phone for people who work on the move, launched by Nokia on 11 March 2003. …
    evidence: "[W]"
    source: "nokia-2003-03-11"
  notable:
    - value: >-
        EDGE downloads at up to 118.4 kbit/s, which Nokia put at more than twice GPRS
      evidence: "[W]"
      source: "nokia-2003-03-11"
spec:
  weight:
    value: "92 g"
    evidence: "[W]"
    source: "nokia-2003-03-11; gsmarena-2004"
```

- **A paragraph** is plain text in the catalog's own words: no Markdown or HTML marks, no address (its sources name
  those), no line break, tab or double space. It holds at most 900 characters, a notable fact at most 240, and no word
  longer than 100; it is stored as a block wrapped at 120 columns ([The YAML](#the-yaml)), and the limits count its
  unwrapped text. A sentence that needs a source of its own is a cell of its own: a notable fact, or a cell of `spec`.
- **The forms the tool checks**: `form_factor` is one of `bar`, `fold`, `slide`, `swivel`, `flip`, `communicator`,
  `terminal`, `other`; `dimensions` is `107 x 45 x 19 mm`, its volume after it where a source gives one (`; 76 cc`);
  `weight` is whole grams, `92 g`; `price` is a currency's code, an amount and what kind of price it is
  (`EUR 220, expected, before taxes and subsidies`); `side_keys` is `<key> <side>` joined by `; `
  (`power top; volume left; push-to-talk right`). The other cells are words.
- **Each web source is listed once**, in the folder's `sources.web`: its `key` (lower-case words joined by `-`, at
  least two: `nokia-2003-03-11`), `kind` (`nokia`, `press`, `review`, `database`, `encyclopedia`, `retailer`,
  `museum`), `publisher`, `title`, the page's own `date` (`null` where it has none), `url`, `archived` (the Internet
  Archive's capture, where the page survives only there) and the day it was `read`. A statement of `about` or `spec`
  cites them by key in its `source`: `"nokia-2003-03-11; gsmarena-2004 (the size); the catalog: parts.keypad"` (`;`
  between the parts, a part's remark in brackets, `the catalog: …` the catalog's own cells). A `[W]` statement there
  cites a key or an address. Every key cited is listed, and an entry that no statement of `about` or `spec` cites is
  stale and fails. The date cells write their addresses in full ([A date](#a-date)).
- **A variant may show its model's section** (`same_as`): `about` or `spec` may name the product type whose section it
  shows, one that shares its model or that its `identity.relations` names, and whose own section names no `same_as`.
  The cells written beside `same_as` are the variant's own and take the other's place. `about.variant`, a paragraph on
  what makes the variant a type of its own, is written exactly where `about.same_as` is. A key a variant cites may be
  its own or the other's.

## The summary

`summary` is the catalog's short reading of the cells, for the index and for sorting: the designator and its other
spellings, the model and its names (the model first), the generation, the family and the nodes, the radio systems, the
category, the dies and PMICs the cells name, the two dates, the record's counts of the library, what the census holds
(`census`, `builds`) and the depth of the documents behind the cells. Its values are plain strings, numbers and lists,
from a fixed set where [the key tables](#the-keys) give one, and carry no evidence of their own: **the cells are the
facts**.
`main_asic` and `pmic` list every die the cells name, the parts list's first; a second entry is an alternative or a
disagreement, which the cells explain.

- **Nine keys are written by `gen`** from the cells (through `same_as`) and copied into `index.yaml`: `category`
  (`identity.category`, which only a product that is not a phone states: `car-phone` or `terminal`; else `phone`),
  `form_factor`, `line`, `weight_g`, `size_mm`, `volume_cc`, `display_in` (the inches `spec.display` begins with),
  `battery_mah` (the first mAh `spec.battery` names) and `photos` (how many pictures the product type shows). A summary
  that disagrees with its cells is a stale file.
- **`depth`** says how much of a product type's firmware the census read, where its library was not read whole (every
  `bb5/` and `dct3/` folder): `full` (every package), `sampled` (one to four packages, which `firmware.census` names)
  or `listed` (the archives' names and directories only). A `dct4/` folder leaves it out: that library was read whole.
- **`packages`** and the version counts beside it are the record's manifest's for `dct4/` (`prior:manifest`) and the
  library's listing for the other two. `packages` is the sum of the counts of `builds.yaml`'s library rows
  ([below](#the-firmware-cells-and-buildsyaml)).

## The firmware cells and `builds.yaml`

The firmware census opens every package of a library, identifies every flash image by its container, decrypts each
software image in memory where it can, and reads it. What it reads of a product type is in three places:

- **the cells of `firmware`**: `census` (the builds, packages, versions, dates and decryption outcomes, or why nothing
  was read: a locked shelf, no package), `versions`, `asic_ids`, `core`, `block_table`, `ram`, `flash_ids`, `dsp`,
  `aux_dsp`, `self_tests`, `tasks`, `drivers`, `java`, `symbian` and `product_codes`, each citing the census
  (`census:dct4` and the part of it). A product type has them where its builds were read. A statement that begins
  **"by the images"** in another section (the main ASIC, the core, the DSP, the RAM, the flash, the display) is the
  census's too: it stands beside the documents' statements and never replaces one;
- **`builds.yaml`**, one entry a build. A **build** is a distinct plaintext (two containers of one plaintext are one
  build released twice): `build` is its SHA-256, or its container's where the image stays encrypted. A build is listed
  under **every** product type its identity and its packages name, so the files' entries add up to more than the
  library's distinct builds. An entry gives the version and the date as the image spells them, and where the version
  was read; the decryption outcome (`supported`: the checksum closes; `partial`: decrypted, with no checksum to hold
  it to; `refused`: left encrypted; `not-attempted`: an image the census does not decrypt; `plain`); the product types
  it serves; the ASIC ids its containers accept; the digest of its hardware block table; its software images (role,
  file name, size, digest); its DSP programs (the slot, `dsp` on a die with one DSP and `cdsp` and `adsp` on TIKU;
  where it starts; its size; its `CodeId`, the SHA-256 of the program as the image holds it); and the packages that
  carry it (file name, size, digest). `variant` and `status` (retail, field test, engineering) are `null`: the images
  do not say;
- **the library rows** of `builds.yaml` (`library`): the packages the library holds of the type, a row per spelling
  of the record's manifest with its `row`, and a row per other library that holds packages of it with `row: null` (the
  BB5 library's listing, the DCT-3 collection). The folder's `sources.record` names the same numbered rows.

**BB5 and DCT-3** have the same cells where the same thing exists, citing their own census (`census:bb5`,
`census:dct3`), and two of their own: `layout`, a BB5 build's devices (the cellular engine's NOR, the application
engine's NAND, MuxOneNAND, MMC), where its table of contents sits and its partitions by name and size, or a DCT-3
build's flash base, its MCU image's extent and its language packs; and `loaders`, the loaders a BB5 package carries,
by engine and name, with the core class each is built for. **Of a BB5 security partition only the name is recorded.**
`core` is the class by what the code does (ARM7TDMI-class with no MMU on DCT-3; ARM926-class or ARM11-class on BB5);
`dsp` gives the programs by digest: on BB5 the `DSP0` partition, one a build; on DCT-3 the one run of C54x code an MCU
image carries, which the MCU uploads beside the DSP's mask ROM (no package holds the ROM). `block_table`, `ram` and
`flash_ids` are DCT-4's; `memory.eeprom` is DCT-3's (a serial EEPROM, or an area of the flash). A BB5 build is a
distinct core image (`role: core`), a DCT-3 build a distinct MCU image (`role: mcu`); both are plain.

Neither file holds anything of an image but names, sizes, addresses, counts and digests: nothing of how an image is
enciphered, and nothing of BB5's signing, certificates or keys.

## The hardware list and the hardware inventory

`hardware.yaml` is the hardware inventory: one item per chip, part or class the products carry (a main ASIC's die
class, a core, a DSP arrangement, a PMIC, an RF IC, a memory arrangement, a display by its raster, a display driver a
build names, a camera module, a Bluetooth chip), with what it is in plain words and the names and codes the documents
print. An item may be a class: "UPP8M v4.x" is one item for five printed revisions, "colour 128 x 160" one for every
panel of that raster; the single revisions, markings and order codes are in the products' cells.

A product's `hardware` list names the items it carries: the `item`, the `basis` (the `documents`, the `firmware`,
`both`, or `prior-work` where no document sizes the part) and the cells it is read `from`. It is the catalog's reading
of the cells, as the summary is. A driver a build names places a part only where a document names the part too: a
build links drivers for parts its board may not carry. `gen` writes each item's `products` from the products' lists,
and an item no product carries fails as stale.

The kind **`link`** holds the links between two processor nodes of one phone (XBUS and XABUS, MADI, BB5's eight-wire
link between the modem and the application processor, DCT-3's FBUS to a second processor); a product type with more
than one node carries one where a document names it.

**`processor`** is on a part with a program of its own (a camera DSP, a keyboard controller, a Bluetooth chip, the
MAD's DSP with its mask ROM) and on the second processors `elan` and `mu4`: its instruction set where a source names
it, where its program comes from (`in-package`, `host-loaded`, `on-chip`, `unknown`), its interface to the phone, and
what of the phone needs it.

## The pictures

`photos` is a list, the lead first: **every product picture Nokia published** of the product type (every side, pose
and colour, angled views, groups of phones, details, the box), Nokia's press and marketing pictures only, never a
photograph of a unit by anyone else. `kind` says where a picture comes from: `Nokia press photo`,
`picture from Nokia's site` or `third-party copy of an official picture`. A picture of the folder's own is recorded
so:

```yaml
- file: "dct4/6610i-rm37/back-dark-blue.webp"
  original_format: "tif"
  view: "back"
  colour: "dark blue"
  kind: "Nokia press photo"
  confidence: "high"
  source_url: "http://web.archive.org/web/20040502220104/http://www.nokia.com/nokia/1,8764,33325,00.html?appId=6610i"
  image_url: "http://web.archive.org/web/20060508200559id_/http://nds2.photos.nokia.com:80/press/photo/…"
  date_read: "2026-10-11"
  terms: "Press Use Only. Copyright © Nokia, 2004. These pictures are intended for press use only. The pictures must not be altered in any way."
  sha256: "6b652650f15279d484323e7a1e60def0b322de3cb26e8bb1707e38b53fd1b606"
  bytes: 8279376
  width: 885
  height: 2023
  file_sha256: "3befe85f811796659e7f5b64cf621d9176c75b75e266c2e5b9755c637d4ad9a1"
  file_bytes: 26022
  file_width: 350
  file_height: 800
  note: "the back, white ground; the TIFF of the press photo bank's high-resolution ZIP (04_6610i_high), …"
```

- **The display copy** (`file`, with its `file_sha256`, `file_bytes`, `file_width` and `file_height`) is a WebP,
  quality 80, sRGB, with no metadata, its long edge at most 1,200 pixels for the lead and 800 for any other picture,
  never larger than its original. It is a file of ngfxe-assets' `product-catalog/`, and `file` is its path there:
  the lead's is `<generation>/<folder>/lead.webp`; any other's is
  `<generation>/<folder>/<view>[-<pose>][-<colour>][-<n>].webp`, the words as slugs and `-2`, `-3` where two would
  share a name. Every one is in plain git, never Git LFS, so a clone shows every picture.
- **The picture as fetched**, its bytes unchanged, is the original: its `sha256`, `bytes`, `width` and `height`, and
  its `original_format` (its extension) ([The originals](#the-originals)).
- `view` is one of `front`, `back`, `left`, `right`, `top`, `bottom`, `angled`, `group`, `detail`, `box`; `pose`, for
  a phone that opens, one of `closed`, `open`, `slide-open`, `swivel-turned`; `colour` and `cover` are in the source's
  words; `confidence` (`high`, `medium`, `low`) is how sure it is that the picture shows this product type;
  `source_url`, `image_url` and `date_read` say where and when it was found; `note` says what it shows, in the
  catalog's own words.
- **Its terms** (`terms`) are Nokia's, word for word as the page that offered it printed them: the press photo
  bank's pages print a heading, "Press Use Only", over "Copyright © Nokia, <year>. These pictures are intended for
  press use only. The pictures must not be altered in any way." (its later pages say "media" for "press"). A
  picture whose page was not captured, or was captured without them, has no `terms`, and its row says none were
  recorded.
- **A variant** shows its model's pictures by one entry `same_as: <designator>` (a `note` beside it, nothing else),
  and may add its own; the product type it names has pictures of its own and no `same_as` entry.

The tool refuses a picture whose file is not at its path or is not the one recorded (a display copy's digest, size
and header: a WebP, its long edge within its limit and its original's, nothing beside its pixels: no ICC profile,
EXIF, XMP or animation), a Git LFS pointer, a file of a product's pictures no entry names, a folder of pictures no
product type has, a name its view, pose and colour do not give, and an original. A picture is at most **200 KiB**.
Each picture is an entry of the assets' `ATTRIBUTION.yaml` (whose it is, where it was found and when, on what terms,
what was done to it), which `cargo xtask assets attribution` writes from these records. Only `dct4/` folders have
pictures; [the front page](README.md#counts) counts them.

### The originals

**Only display copies are committed.** The originals are kept outside the repository, and the catalog works without
them: a record keeps its original's identity (`original_format`, `sha256`, `bytes`, `width`, `height`). The tool
refuses a record's `original` and an original among the pictures, and the guard refuses any file
named as an original. Nothing reads the originals unless a person names their folder: then
`cargo xtask catalog originals --at <dir>` holds each one to its record's size and SHA-256, and the catalog browser can
serve them.

## Conflicts and questions

- `open_questions.conflicts`: each names the cell it is `about` (`section.key`), its `kind`, both sides and the
  source. `record` is a Nokia document against the record, what the record says in `record`: these are the catalog's
  corrections to the record, listed under [Corrections to the record](README.md#corrections-to-the-record).
  `documents` is Nokia's documents against each other (a text carried over from another product's manual, a parts
  list against a block diagram); both readings stay. `firmware` is the images against the record or the documents:
  what those say in `record`, what the images say in `finding`.
- `open_questions.questions`: what stays open, and what `closes_by` it: `firmware` (a read of an image beyond the
  census), `documents` (a page to render, a missing manual), `hardware` (a unit) or `census` (images the census has not
  read). `answer` says how far later work narrowed a question; one it settled is `answered`, and keeps its `answer`.
- `index.yaml` counts each product type's conflicts and open questions, and lists its cells that hold nothing but
  unknowns (`unknown_cells`).

## Sources

Every statement says in `source` where it was read, in one of these forms; a `;` separates two, and a part in
brackets is a remark on the part before it.

| Form | Means |
|---|---|
| an id of [`sources.yaml`](sources.yaml), and what follows it | a source listed once there, with what it is and how it was read: `census:dct4 core` (the firmware census of the DCT-4 library, the part of it named), `prior:manifest row 129` (the record's manifest of the library, its row), `prior:matrix row 6233 / 6234 RM-145` (the record's hardware matrix, its row), `reading:bb5` (the catalog's reading of the BB5 documents), `survey:dossiers`, `web:forum-nokia-devices` |
| `doc:<set>/<issue>/<chapter> p. N` | a set of Nokia's service documents (`sources.yaml` names its models and product types), then the issue's folder, the chapter's file and the page. **`p. N` is the PDF page index of that file** (1 is its first page), not the printed page; `pr.` marks a printed page where the reading gave one, `rendered` a page read from a render. A set's own short forms follow the id: `doc:rm159/L3L4 p. 12` (the L3/L4 manual), `doc:rm578/Iss3/L3L4` (an issue), `doc:rm635/Sch p. 4` (the schematics), `doc:rm578/L1L2-2.0` (an L1/L2 manual), `doc:rm578/SB/<name>` and `SB-nnn` (a bulletin), `… .xls sheet 'name' r. N` (a spare-parts spreadsheet), `doc:nhm5/L3 L4 Issue 2 2002-04 …/3-nhm-2.pdf p. 28` (a DCT-3 manual's chapter) |
| a part after `;` that names no set | a page of the same set as the part before it |
| `Z`, `Z-S`, `Z-SB`, `Z-L12`, `Z-XLS`, `Z1`, `Z2` | short names that a folder's `sources.documents` defines for the sets it read (`Z = doc:rh64 :: L3 L4 Issue 5 2007-02 …`) |
| `prior:matrix: <chapter> p. N` | the hardware matrix's row, and the chapter and page the row was read from: the row's own source, not read again unless the cell also cites the chapter |
| a key of the folder's `sources.web` | a web page the folder lists once ([The account and the specification](#the-account-and-the-specification)) |
| `https://…, read 2026-10-09`, `http://… (http://web.archive.org/web/…), read 2026-10-10` | a web page named in place: its address first, the Internet Archive's capture in brackets where the page survives only there, and the day it was read ([A date](#a-date)) |
| `the catalog: RH-18`, `the catalog: parts.camera` | the catalog's own cell: the product type an inherited date repeats, or a cell of the folder |

**`sources.yaml`** ([its keys](#sourcesyaml)) holds each source once, by kind: the catalog's measurements (the firmware
census of each library, `census:`), the record (`prior:`: the DCT-4 library's manifest, the hardware matrix read from
Nokia's parts lists, the earlier surveys), its readings of Nokia's documents (`reading:`), surveys of particular phones
(`survey:`), listings by name (`listing:`), web pages (`web:`) and the sets of Nokia's service documents (`doc:`). A
statement of the record yields to the documents and the census, and a disagreement stays in
`open_questions.conflicts`. The census and the documents are cited for the facts read from them, a document quoted
briefly where a statement rests on its words; no firmware image and no document is part of the catalog. A folder's
`sources.readings` lists the readings and the census its cells hold.

**A section number follows an id only where the source is public**: a published document or a public page
(`RFC 4867 §5.3`, or a set of Nokia's documents by its page). The census, the record and the surveys are not
published, so after a `census:`, `prior:` or `survey:` id a statement says in words what part of the source it rests on
(`census:dct4 core`, `survey:tiku-wd2 holds this phone in depth: the parts`), and the entry of `sources.yaml` is the
citation; a row of the record's manifest or matrix may follow the id.

The tool holds every id that a string of the catalog cites to an entry of `sources.yaml`, and every entry to a
citation: an entry nothing cites is stale.

## The keys

Every key of the files above but `index.yaml`, in each file's order: what it holds, whether it is required and what it
means. `gen` writes these tables from `schema.rs`.

<!-- @generated begin products-schema: `cargo xtask catalog gen` -->

### `facts.yaml`

A product type's facts. Top-level keys, in the file's order:

| Key | Holds | | Meaning |
|---|---|---|---|
| `schema` | an integer | required | **Schema** — the schema's version: 7 |
| `summary` | a mapping | required | **Summary** — the catalog's short readings of the cells below, for the index |
| `about` | a mapping | required | **The account** — the phone's account in the catalog's own words: six paragraphs and the notable facts |
| `spec` | a mapping | required | **The specification** — the specification a person expects, each cell a fact |
| `photos` | a list of mappings | required | **Photos** — the pictures, the lead first: every product picture Nokia published; an empty list where none is found |
| `identity` | a mapping | required | Identity |
| `silicon` | a mapping | required | Silicon |
| `memory` | a mapping | required | Memory and media |
| `parts` | a mapping | required | Parts |
| `boards` | a mapping | required | Boards and hardware-id variants |
| `firmware` | a mapping | required | Firmware |
| `hardware` | a list of mappings | required | **Hardware** — the inventory items the product carries: the catalog's reading of the cells above |
| `open_questions` | a mapping | required | Open questions and conflicts |
| `sources` | a mapping | required | Sources |

#### `facts.yaml`: `summary`

| Key | Holds | | Meaning |
|---|---|---|---|
| `designator` | a string | required | **Type designator** — the product type: the catalog's key, as the firmware library spells it |
| `aliases` | a list of strings | required | **Also written** — other spellings of the designator in the record or the documents (the same product type) |
| `model` | a string | required | **Model** — the marketing model the folder is named by |
| `names` | a list of strings | required | **Marketing names** — every marketing name the product type is sold under, the model first |
| `generation` | one of `dct3`, `dct4`, `bb5` | required | **Generation** — the firmware's image platform generation: the folder above the product's |
| `family` | a string | required | **Family** — the family of the main (cellular) ASIC: a family of the product's generation in `hardware.yaml`, or `unknown` until an image or a document says |
| `nodes` | a list of strings | required | **Nodes** — the processor nodes of the board, each a node of `hardware.yaml`: the cellular node first, then an application processor or an auxiliary DSP |
| `radio` | a list of `gsm`, `wcdma`, `cdma`, `tdma`, `amps` | required | **Radio** — the radio systems |
| `category` | one of `phone`, `car-phone`, `terminal` | required | **Category** — `identity.category`'s first statement's value, `phone` where it has none: written by the generator |
| `main_asic` | a list of strings | required | **Main ASIC** — the dies the cells name, the parts list's first; several where the documents give alternatives or disagree |
| `pmic` | a list of strings | required | **PMIC** — the energy-management ASICs the cells name, in the same order |
| `dsp` | a string | required, may be `null` | **DSP** — the DSP arrangement and the MCU-DSP interface the record gives the die class |
| `ui` | a string | required, may be `null` | **UI** — the UI platform and edition, from the sources the record cites |
| `announced` | a string | required, may be `null` | **Announced** — when the product was announced: `identity.announced`'s first statement's value, a date as precise as its source (`2003-06-17`, `2003-06`, `2003-Q2`, `2003`); `null` when unknown |
| `released` | a string | required, may be `null` | **Released** — when it first went on sale or began shipping: `identity.released`'s first statement's value, in the same forms; `null` when unknown |
| `form_factor` | one of `bar`, `fold`, `slide`, `swivel`, `flip`, `communicator`, `terminal`, `other` | required, may be `null` | **Form** — `spec.form_factor`'s first statement's value (through `same_as`): written by the generator; `null` when unknown |
| `line` | a string | required, may be `null` | **Line** — `spec.line`'s first statement's value, Nokia's line (`XpressMusic`, `Nseries`): written by the generator |
| `weight_g` | an integer | required, may be `null` | **Weight (g)** — the grams of `spec.weight`'s first statement: written by the generator |
| `size_mm` | a string | required, may be `null` | **Size (mm)** — the three sides of `spec.dimensions`' first statement (`107 x 45 x 19`): written by the generator |
| `volume_cc` | an integer | required, may be `null` | **Volume (cc)** — the volume `spec.dimensions`' first statement gives after its sides: written by the generator |
| `display_in` | a string | required, may be `null` | **Display (in)** — the inches `spec.display`'s first statement begins with (`2.0`), where it does: written by the generator |
| `battery_mah` | an integer | required, may be `null` | **Battery (mAh)** — the first capacity in mAh `spec.battery`'s first statement names: written by the generator |
| `photos` | an integer | required | **Pictures** — how many pictures the product type shows: its own and, with a `same_as` entry, its model's — written by the generator |
| `packages` | an integer | required | **Packages (the record)** — firmware packages in the library by the record's manifest (`dct4`: `prior:manifest`) or by the census's listing and walk (`bb5`, `dct3`) |
| `mcu_sw_versions` | an integer | required, may be `null` | **MCU SW versions (the record)** — distinct MCU software versions the record's manifest reads; `null` where the product has no package |
| `first_version` | a string | required, may be `null` | **First version** — the lowest version the record read |
| `last_version` | a string | required, may be `null` | **Last version** — the highest version the record read |
| `census` | one of `joined`, `no-build`, `locked`, `none`, `pending` | required | **Census** — what the firmware census holds: `joined` (builds read), `no-build` (packages on its shelf, no build read), `locked` (its packages are on a locked shelf), `none` (no package names it), `pending` (the generation's census is not joined yet) |
| `builds` | an integer | required, may be `null` | **Builds** — builds the census read: distinct plaintexts, a shared build counted under each type it serves; `null` where none |
| `depth` | one of `full`, `sampled`, `listed` | optional | **Depth of the firmware facts** — how much of the type's firmware the census read, for a generation whose library was not read whole: `full` (every package), `sampled` (some of its packages), `listed` (its archives' names and directories only); left out where the whole library was read |
| `documents` | one of `full`, `partial`, `sibling`, `none` | required | **Documents** — the depth of the service documents behind the cells: `full` (an L3/L4 manual covering the type was read), `partial`, `sibling` (a sibling's documents only), `none` |

#### `facts.yaml`: `about`

| Key | Holds | | Meaning |
|---|---|---|---|
| `same_as` | a string | optional | **Same as** — the product type whose account this one shows (a variant's model): the cells written beside it are this one's own |
| `overview` | a paragraph, or a list of paragraphs | required (unless `same_as`) | **Overview** — what the phone was: when Nokia made it public, what for, its selling points — the paragraph a person reads first |
| `lineup` | a paragraph, or a list of paragraphs | required (unless `same_as`) | **In the line-up** — its place in Nokia's line-up of the day: the line or series, its neighbours and the phones announced with it, the markets |
| `design` | a paragraph, or a list of paragraphs | required (unless `same_as`) | **Design** — its shape and size, its keys, its colours and covers, who it was designed for |
| `inside` | a paragraph, or a list of paragraphs | required (unless `same_as`) | **Inside** — what the catalog knows of its insides, in plain words, citing the catalog's own cells |
| `reception` | a paragraph, or a list of paragraphs | required (unless `same_as`) | **Reception** — how it was received: the reviews of the day, sales or awards where a source says |
| `after` | a paragraph, or a list of paragraphs | required (unless `same_as`) | **After it** — what followed it, where a source names a successor or says how it was replaced |
| `variant` | a paragraph, or a list of paragraphs | optional | **The variant** — with `same_as` only, and then required: what makes this product type a type of its own (bands, market, a part left out) |
| `notable` | a list of notable facts | required (unless `same_as`) | **Notable** — interesting facts: a first, an oddity, a number — each a short statement with its tag and source; an empty list where none is known |

#### `facts.yaml`: `spec`

| Key | Holds | | Meaning |
|---|---|---|---|
| `same_as` | a string | optional | **Same as** — the product type whose specification this one shows (a variant's model): the cells written beside it are this one's own |
| `form_factor` | a fact, or a list of facts | required (unless `same_as`) | **Form** — one of `bar`, `fold`, `slide`, `swivel`, `flip`, `communicator`, `terminal`, `other` |
| `dimensions` | a fact, or a list of facts | required (unless `same_as`) | **Size** — `107 x 45 x 19 mm`, its volume after it where a source gives one (`107 x 45 x 19 mm; 76 cc`); a phone that opens, closed |
| `weight` | a fact, or a list of facts | required (unless `same_as`) | **Weight** — `92 g` |
| `display` | a fact, or a list of facts | required (unless `same_as`) | **Display** — words: its size in inches first where a source gives it (`2.0 in, …`), pixels, colours, kind |
| `battery` | a fact, or a list of facts | required (unless `same_as`) | **Battery** — words: the battery's name, chemistry, capacity in mAh |
| `endurance` | a fact, or a list of facts | required (unless `same_as`) | **Endurance** — words: talk, standby, music or games times as the source gives them |
| `camera` | a fact, or a list of facts | required (unless `same_as`) | **Camera** — words |
| `memory` | a fact, or a list of facts | required (unless `same_as`) | **Memory** — words: for the user, its card |
| `connectivity` | a fact, or a list of facts | required (unless `same_as`) | **Connectivity** — words: the radio and its data, the links and connectors |
| `media` | a fact, or a list of facts | required (unless `same_as`) | **Media** — words: music, radio, video, games, the browser, Java |
| `colours` | a fact, or a list of facts | required (unless `same_as`) | **Colours** — the colours and covers as sold, in the source's names |
| `side_keys` | a fact, or a list of facts | optional | **Side keys** — where the keys on its sides are: `<key> <side>` joined by `; `, the keys `power`, `volume` and `push-to-talk`, the sides `top`, `left` and `right` (`power top; volume left`); left out where no source says |
| `price` | a fact, or a list of facts | required (unless `same_as`) | **Price** — a currency's code, an amount and what kind of price: `EUR 220, expected, before taxes and subsidies` |
| `market` | a fact, or a list of facts | required (unless `same_as`) | **Market** — who it was for, and where it was sold first |
| `line` | a fact, or a list of facts | required (unless `same_as`) | **Line** — Nokia's line (`XpressMusic`, `Nseries`, `Eseries`, `classic`, …) |
| `predecessor` | a fact, or a list of facts | required (unless `same_as`) | **Predecessor** — a model and its designator, where a source names one: `the <model> (<designator>)` |
| `successor` | a fact, or a list of facts | required (unless `same_as`) | **Successor** — the same, for what followed it |
| `sales` | a fact, or a list of facts | required (unless `same_as`) | **Sales** — units and period, where a source gives them |
| `sales_package` | a fact, or a list of facts | required (unless `same_as`) | **In the box** — what came in the box |

#### `facts.yaml`: `photos`

| Key | Holds | | Meaning |
|---|---|---|---|
| `same_as` | a string | optional | **Same as** — an entry that is this alone (and a `note`): the designator of the product type whose pictures this one shows — a variant's model, whose list has none of its own; at most one such entry |
| `file` | a string | optional | **File** — the display copy in the pictures' folder (ngfxe-assets' `product-catalog/`), a WebP in plain git: `<generation>/<folder>/lead.webp` for the list's first entry, at most 1,200 px on its long edge, `<generation>/<folder>/<view>[-<pose>][-<colour>][-<n>].webp` for another, at most 800 px — quality 80, sRGB, no metadata, never larger than its original |
| `original_format` | one of `jpg`, `png`, `tif`, `eps`, `gif`, `webp`, `bmp` | optional | **Original's format** — the original's format, as its extension (`jpg`, `tif`: never `jpeg` or `tiff`); the original is held outside the repository |
| `view` | one of `front`, `back`, `left`, `right`, `top`, `bottom`, `angled`, `group`, `detail`, `box` | optional | **View** — what the picture shows: one of the six sides, or an angled view, a group of phones, a detail, the box |
| `pose` | one of `closed`, `open`, `slide-open`, `swivel-turned` | optional | **Pose** — for a phone that opens: as the picture shows it; left out for a bar |
| `colour` | a string | optional | **Colour** — the colour as the source names it (`dark grey`) |
| `cover` | a string | optional | **Cover** — a cover's name, where the colour is a cover's |
| `kind` | one of `Nokia press photo`, `picture from Nokia's site`, `third-party copy of an official picture` | optional | **Kind** — where the picture comes from: Nokia's press photo bank, Nokia's own site, or a third party's copy of an official picture — Nokia's pictures only |
| `confidence` | one of `high`, `medium`, `low` | optional | **Confidence** — how sure it is that the picture shows this product type |
| `source_url` | a string | optional | **Source page** — the page it was found on |
| `image_url` | a string | optional | **Image URL** — the picture's own address |
| `date_read` | a string | optional | **Read on** — the date it was fetched |
| `terms` | a string | optional | **Terms** — Nokia's terms for the picture, word for word as the page that offered it printed them (`Press Use Only. Copyright © Nokia, 2003. These pictures are intended for press use only. The pictures must not be altered in any way.`); left out where no page that offered it was captured with them |
| `sha256` | a string | optional | **SHA-256** — the digest of the original, the file kept outside the repository (`cargo xtask catalog originals` holds a folder of originals to it) |
| `bytes` | an integer | optional | **Bytes** — the original's size |
| `width` | an integer | optional | **Width** — the original's width in pixels |
| `height` | an integer | optional | **Height** — the original's height in pixels |
| `file_sha256` | a string | optional | **Display copy's SHA-256** — the digest of `file`, which the guard and the size check compare |
| `file_bytes` | an integer | optional | **Display copy's bytes** — the size of `file` |
| `file_width` | an integer | optional | **Display copy's width** — in pixels, from its header |
| `file_height` | an integer | optional | **Display copy's height** — in pixels, from its header |
| `note` | a string | optional | **Note** — what it shows, in the catalog's own words: a watermark, a stand-in, a second unit beside it |

#### `facts.yaml`: `identity`

| Key | Holds | | Meaning |
|---|---|---|---|
| `designator` | a fact, or a list of facts | required | **Type designator** — the designator and its other spellings, each with where it is printed |
| `generation` | a fact, or a list of facts | required | **Generation** — the image platform generation |
| `label` | a fact, or a list of facts | required | **Nokia's label** — what Nokia's documents call the generation (`DCT4`, `DCT4.5`): a label, not a family |
| `names` | a fact, or a list of facts | required | **Marketing names** — the names, and which document or package gives each |
| `relations` | a fact, or a list of facts | required | **Relatives** — parent, children and regional variants |
| `radio` | a fact, or a list of facts | required | **Radio systems and bands** — systems, bands, data classes |
| `ui_platform` | a fact, or a list of facts | required | **UI platform** — the UI platform and edition |
| `announced` | a fact, or a list of facts | required | **Announced** — the day Nokia made the phone public (its release or its launch event), as precisely as the source gives it: a day, a month, a quarter or a year; the first statement is the one published, an inherited one is `[D]` with `the catalog: <designator>` |
| `released` | a fact, or a list of facts | required | **Released** — when it first went on sale or began shipping, in the same forms; the note names the market where the source does; an expected date is no release |
| `dates` | a fact, or a list of facts | required | **Documents' dates** — the issue dates of the service documents |
| `category` | a fact, or a list of facts | optional | **Category** — what kind of product it is where it is not a phone: `car-phone` or `terminal`; left out for a phone |

#### `facts.yaml`: `silicon`

| Key | Holds | | Meaning |
|---|---|---|---|
| `family` | a fact, or a list of facts | required | **Family and nodes** — the family as the documents show it; the nodes where there is more than one |
| `main_asic` | a fact, or a list of facts | required | **Main ASIC** — the die, its marking, order code and package; alternatives by hardware id |
| `main_asic_alternatives` | a fact, or a list of facts | optional | **Main ASIC alternatives** — where a reading kept the alternatives apart |
| `arm_core` | a fact, or a list of facts | required | **ARM core** — the MCU core as the documents state it or as an image measures it; boot ROM, internal RAM |
| `clocks` | a fact, or a list of facts | required | **Clocks** — the references and the buses' clocks |
| `dsp` | a fact, or a list of facts | required | **DSP arrangement** — how many DSPs, which generation, the MCU-DSP interface |
| `pmic` | a fact, or a list of facts | required | **PMIC** — the energy-management ASIC and its alternatives |
| `companions` | a fact, or a list of facts | required | **Other companions** — other bus devices and second processors |
| `rf` | a fact, or a list of facts | required | **RF** — the RF IC and the power amplifier |

#### `facts.yaml`: `memory`

| Key | Holds | | Meaning |
|---|---|---|---|
| `flash` | a fact, or a list of facts | required | **Flash** — the NOR dies: kind, size, chip selects |
| `ram` | a fact, or a list of facts | required | **RAM** — external and internal RAM |
| `eeprom` | a fact, or a list of facts | optional | **EEPROM** — a serial or parallel EEPROM, or the flash area that stands in for one (DCT-3) |
| `nand_combo` | a fact, or a list of facts | required | **NAND and combo packages** — combo packages, NAND, mass memory |
| `card` | a fact, or a list of facts | required | **Memory card** — the card kind and its host |
| `user_drive` | a fact, or a list of facts | required | **User drive** — where the user's files live |

#### `facts.yaml`: `parts`

| Key | Holds | | Meaning |
|---|---|---|---|
| `display` | a fact, or a list of facts | required | **Display** — panels, colours, interface, controller where named |
| `keypad` | a fact, or a list of facts | required | **Keypad** — the key matrix, extra keys, fold or slide |
| `camera` | a fact, or a list of facts | required | **Camera** — sensor and path |
| `audio` | a fact, or a list of facts | required | **Audio** — amplifiers, speakers, codecs |
| `fm` | a fact, or a list of facts | required | **FM radio** — the receiver and its bus |
| `bluetooth` | a fact, or a list of facts | required | **Bluetooth** — the chip or module and its interface |
| `irda` | a fact, or a list of facts | required | **IrDA** — the transceiver |
| `usb` | a fact, or a list of facts | required | **USB** — the controller |
| `connector` | a fact, or a list of facts | required | **Connector** — the system connector |
| `vibra` | a fact, or a list of facts | required | **Vibra** — the motor and its drive |
| `lights` | a fact, or a list of facts | required | **Lights** — LEDs and their drivers |
| `sensors` | a fact, or a list of facts | required | **Sensors** — lid, slide, light, proximity and others |
| `battery` | a fact, or a list of facts | required | **Battery and SIM** — the battery, the SIM |
| `unusual` | a fact, or a list of facts | required | **Unusual** — what no other cell holds |

#### `facts.yaml`: `boards`

| Key | Holds | | Meaning |
|---|---|---|---|
| `engine` | a fact, or a list of facts | required | **Boards** — engine, module and PWB codes |
| `hwid` | a fact, or a list of facts | required | **Hardware-id variants** — hardware ids, what each changes, the software each needs |
| `sw_prerequisites` | a fact, or a list of facts | optional | **Software prerequisites** — where a reading kept them apart |

#### `facts.yaml`: `firmware`

| Key | Holds | | Meaning |
|---|---|---|---|
| `census` | a fact, or a list of facts | required | **Census** — what the firmware census read of the product type: builds, packages, versions, dates, decryption; or why it read none |
| `library` | a fact, or a list of facts | required | **In the library (the record)** — packages and versions, by the record's manifest |
| `record` | a fact, or a list of facts | optional | **The record's measurements** — what the record and earlier measurements hold about the images |
| `sw_named` | a fact, or a list of facts | optional | **Software named by the documents** — versions the bulletins name |
| `versions` | a fact, or a list of facts | optional | **Versions read** — the versions of the builds, as the images spell them |
| `asic_ids` | a fact, or a list of facts | optional | **Accepted ASIC ids** — the ASIC ids the containers accept, and how the list changes over the builds |
| `core` | a fact, or a list of facts | optional | **Core, by the code** — what the builds do with coprocessor 15, and the architecture level by their instruction forms |
| `block_table` | a fact, or a list of facts | optional | **Hardware block table** — the linker's table of hardware block addresses: its rows and digest |
| `ram` | a fact, or a list of facts | optional | **RAM, by the images** — the RAM marks of the linker's table, or the external RAM the MMU table or the boot maps size |
| `flash_ids` | a fact, or a list of facts | optional | **Flash parts the driver knows** — the JEDEC ids in the flash driver's table |
| `layout` | a fact, or a list of facts | optional | **Flash layout** — the devices and the partitions the builds write: BB5's table of contents and its partitions by name and size (a security partition by its name alone), DCT-3's flash extents and language packs |
| `loaders` | a fact, or a list of facts | optional | **Loaders** — the loaders a build carries, the class of their code, and a loader's memory layout table (BB5) |
| `dsp` | a fact, or a list of facts | optional | **DSP programs** — the interface the builds name, the programs per slot, their size and head |
| `aux_dsp` | a fact, or a list of facts | optional | **Auxiliary DSP images** — DSP images the packages carry as files of their own |
| `self_tests` | a fact, or a list of facts | optional | **Self-tests** — the start-up self-tests a manual or an image lists |
| `tasks` | a fact, or a list of facts | optional | **OS tasks** — how many tasks a build names |
| `drivers` | a fact, or a list of facts | optional | **Hardware drivers** — the drivers a build names by source file, sorted by kind |
| `java` | a fact, or a list of facts | optional | **Java** — the MIDP and CLDC versions a build names |
| `symbian` | a fact, or a list of facts | optional | **Symbian side** — platform tokens and the ROM's device drivers, as listed |
| `product_codes` | a fact, or a list of facts | optional | **Product codes** — how many product codes the packages' manifests carry |

#### `facts.yaml`: `hardware`

| Key | Holds | | Meaning |
|---|---|---|---|
| `item` | a string | required | **Item** — an item of `hardware.yaml`, by its id |
| `basis` | one of `documents`, `firmware`, `both`, `prior-work` | required | **Basis** — what places it on this product: the `documents`' statements, the `firmware` (the builds), `both`, or `prior-work` where no document sizes it (the record's manifest or its hardware matrix) |
| `from` | a list of strings | required | **Read from** — the cells it is read from, `section.key` |

#### `facts.yaml`: `open_questions`

| Key | Holds | | Meaning |
|---|---|---|---|
| `conflicts` | a list of mappings | required | **Conflicts** — readings that disagree, both kept |
| `questions` | a list of mappings | required | **Questions** — what stays open and what would close it |
| `remarks` | a fact, or a list of facts | optional | **The reading's remarks** — a reading's own remarks on its row |

#### `facts.yaml`: `sources`

| Key | Holds | | Meaning |
|---|---|---|---|
| `readings` | a list of strings | required | **Readings** — the readings whose cells the file holds: `reading:<generation>` for Nokia's documents, and `census:<generation>` once the firmware census is joined |
| `record` | a list of mappings | required | **The record's rows** — the rows of the record's manifest (`prior:manifest`) the product type merges, as it has them |
| `documents` | a list of strings | required | **Documents** — the documents read, and the short names the sources use |
| `documents_status` | a string | required, may be `null` | **Documents' state** — what is present and what is missing |
| `web` | a list of mappings | required | **On the web** — the folder's web sources, each once, cited by its key from any statement of `about` and `spec`: an empty list where none is read |

#### `facts.yaml`: `open_questions.conflicts`

| Key | Holds | | Meaning |
|---|---|---|---|
| `about` | a string | required | **About** — the cell it concerns, `section.key` |
| `kind` | one of `record`, `documents`, `firmware` | required | **Kind** — `record`: the documents against prior work (a correction of the record); `documents`: Nokia's documents against each other; `firmware`: the images against the record or the documents |
| `record` | a string | required, may be `null` | **The record** — what the record says (required for `record`); for `firmware`, what the record or the documents say |
| `finding` | a string | required | **The finding** — what the documents say, both readings where they disagree with each other; for `firmware`, what the images say |
| `source` | a string | required | **Source** — the reading and the pages |

#### `facts.yaml`: `open_questions.questions`

| Key | Holds | | Meaning |
|---|---|---|---|
| `question` | a string | required | **Question** — what is open |
| `closes_by` | one of `firmware`, `documents`, `hardware`, `census`, `answered` | required | **Closes by** — what would answer it: `firmware` (a read of an image beyond the census), `documents`, `hardware` (a unit), `census` (images the census has not read); `answered` once it is |
| `source` | a string | required | **Source** — where it was raised |
| `answer` | a string | optional | **Answer** — what was found since: the whole answer (`answered`), or how far it narrows the question |

#### `facts.yaml`: `sources.record`

| Key | Holds | | Meaning |
|---|---|---|---|
| `row` | an integer | required | **Row** — the row of the record's manifest (`prior:manifest`) |
| `designator` | a string | required | **Designator** — as the row spells it |
| `family` | a string | required | **Family** — the row's family |
| `model` | a string | required | **Model** — the row's model |
| `network` | a string | required | **Network** — the row's network |
| `main_asic` | a string | required, may be `null` | **Main ASIC** — the hardware matrix's main ASIC |
| `companion` | a string | required, may be `null` | **Companion** — the hardware matrix's companion |
| `packages` | an integer | required | **Packages** — packages in the library |
| `mcu_sw_versions` | an integer | required, may be `null` | **MCU SW versions** — versions the manifest reads |
| `first_version` | a string | required, may be `null` | **First** — the lowest version |
| `last_version` | a string | required, may be `null` | **Last** — the highest version |

#### `facts.yaml`: `sources.web`

| Key | Holds | | Meaning |
|---|---|---|---|
| `key` | a string | required | **Key** — what a statement's `source` cites it by: lower-case letters, digits and `-`, with a `-` (`nokia-2003-03-11`), unique in the folder |
| `kind` | one of `nokia`, `press`, `review`, `database`, `encyclopedia`, `retailer`, `museum` | required | **Kind** — Nokia's own words, the press, a review, a phone database, an encyclopedia, a retailer, a museum or a collector's site |
| `publisher` | a string | required | **Publisher** — who published it |
| `title` | a string | required | **Title** — its title |
| `date` | a string | required, may be `null` | **Its date** — the page's own date as precisely as it gives it (`2003-03-11`, `2003-03`, `2003-Q1`, `2003`); `null` where it has none |
| `url` | a string | required | **Address** — its address, `http(s)://` |
| `archived` | a string | required, may be `null` | **Archived** — the capture read where the page survives only there (the Internet Archive's); `null` where the live page was read |
| `read` | a string | required | **Read on** — the day it was read, `YYYY-MM-DD` |

#### A fact

Every key of the sections `about`, `spec` and `identity` to `firmware` holds a fact, or a list of facts (a section's `same_as` aside):

| Key | Holds | | Meaning |
|---|---|---|---|
| `value` | a string | required, may be `null` | **Value** — the statement; `null` when it is unknown (then `evidence` is `[U]`) |
| `evidence` | a string | required | **Evidence** — its evidence tag ([A fact](#a-fact) lists them); several tags, in their order, where one statement mixes evidence -- the tags then stay in the value where they apply |
| `source` | a string | optional | **Source** — where it was read: an id of `sources.yaml` with the set, the page, the part or the row after it (`doc:<set>/<chapter> p. N`, `census:dct4 core`), a key of the folder's `sources.web`, a web address with the day it was read, or a cell of the catalog (`the catalog: …`) |
| `note` | a string | optional | **Note** — the reasoning behind a derived value, what an unknown is about, a remark |

### `builds.yaml`

A product type's builds: digests and numbers only.

| Key | Holds | | Meaning |
|---|---|---|---|
| `schema` | an integer | required | **Schema** — the schema's version: 7 |
| `designator` | a string | required | **Type designator** — the product type, as in `facts.yaml` |
| `census` | one of `joined`, `no-build`, `locked`, `none`, `pending` | required | **Census** — as `summary.census` of `facts.yaml` |
| `library` | a list of mappings | required | **In the library (the record)** — the record's counts, a row per designator spelling, and a row per other library that holds packages of the type |
| `census_packages` | an integer | optional | **Packages (the census)** — distinct package files that carry a build of the type |
| `locked_shelves` | a list of strings | optional | **Locked shelves** — the locked shelves named for the product's model, each with its package count |
| `flash_ids` | a list of strings | optional | **Flash ids** — every JEDEC `manufacturer:device` pair the flash drivers of its builds list |
| `builds` | a list of mappings | required | **Builds** — a build per entry: digests, names and numbers only |

#### `builds.yaml`: `library`

| Key | Holds | | Meaning |
|---|---|---|---|
| `row` | an integer | required, may be `null` | **Row** — the row of the record's manifest (`prior:manifest`); `null` for a count that is not the manifest's (the BB5 and DCT-3 libraries, and their packages of a DCT-4 product type: `census:bb5`, `census:dct3`) |
| `designator` | a string | required | **Designator** — as the row spells it |
| `packages` | an integer | required | **Packages** — packages in the library |
| `mcu_sw_versions` | an integer | required, may be `null` | **MCU SW versions** — versions the manifest reads |
| `first_version` | a string | required, may be `null` | **First** — the lowest version |
| `last_version` | a string | required, may be `null` | **Last** — the highest version |
| `source` | a string | required | **Source** — where the counts come from |

#### `builds.yaml`: `builds`

| Key | Holds | | Meaning |
|---|---|---|---|
| `build` | a string | required | **Build** — the build's identity: the SHA-256 of its plaintext (of its container where it stays encrypted) |
| `version` | a string | required, may be `null` | **Version** — the software version, as the image spells it; `null` where it names none |
| `version_source` | a string | required, may be `null` | **Read from** — where the version was read (`identity-block`, `sw.txt`) |
| `date` | a string | required, may be `null` | **Date** — the build date the image prints |
| `variant` | a string | required, may be `null` | **Variant** — the package's variant; not in the images |
| `status` | a string | required, may be `null` | **Status** — retail, field test, engineering; not in the images |
| `decrypt` | one of `plain`, `supported`, `partial`, `refused`, `not-attempted` | required | **Decrypt** — the outcome for the build's software image |
| `designators` | a list of strings | required | **Serves** — the product types the build's identity and packages name |
| `asic_ids` | a list of strings | required | **ASIC ids** — the ASIC ids its containers accept |
| `block_table` | a string | required, may be `null` | **Block table** — the SHA-256 of its hardware block address table; `null` where it carries none |
| `images` | a list of mappings | required | **Images** — the build's software images |
| `dsp_programs` | a list of mappings | required | **DSP programs** — the DSP programs inside the build |
| `packages` | a list of mappings | required | **Packages** — the packages that carry it |

#### `builds.yaml`: `builds.images`

| Key | Holds | | Meaning |
|---|---|---|---|
| `role` | a string | required | **Role** — the image's role in the build (`mcu`, `core`, `ppm`, `content`, `ape`, ...) |
| `name` | a string | optional | **Name** — the flash file's name in the package |
| `size` | an integer | required | **Size** — bytes |
| `sha256` | a string | required | **SHA-256** — the digest of the image as packaged |
| `decrypt` | one of `plain`, `supported`, `partial`, `refused`, `not-attempted` | required | **Decrypt** — the tools' outcome: `plain`; `supported` (decrypted, the checksum closes); `partial` (decrypted, no checksum to hold it to); `refused` (left encrypted); `not-attempted` (an image the tools do not decrypt) |

#### `builds.yaml`: `builds.dsp_programs`

| Key | Holds | | Meaning |
|---|---|---|---|
| `slot` | one of `dsp`, `cdsp`, `adsp` | required | **Slot** — which DSP of the build's node the program is for, by its agent id: `dsp` (a die's one DSP: a UPP's, a WD2's, a RAP's, a MAD's), `cdsp` and `adsp` (TIKU's two); where the program lies is not the slot's to say |
| `at` | a string | optional | **At** — where it starts in the image |
| `size` | an integer | required | **Size** — bytes |
| `code_id` | a string | required | **CodeId** — the SHA-256 of the program as the image holds it: its `CodeId` |

#### `builds.yaml`: `builds.packages`

| Key | Holds | | Meaning |
|---|---|---|---|
| `file` | a string | required | **File** — the package's file name on its shelf |
| `size` | an integer | required | **Size** — bytes |
| `sha256` | a string | required | **SHA-256** — the digest of the package file |

### `hardware.yaml`

At the catalog's root: the hardware inventory -- every chip, part and class the product types carry.

| Key | Holds | | Meaning |
|---|---|---|---|
| `schema` | an integer | required | **Schema** — the schema's version: 7 |
| `families` | a list of mappings | required | **Families** — the families of main ASICs, per generation, in the index's order |
| `nodes` | a list of mappings | required | **Nodes** — the processor nodes a board is made of |
| `kinds` | a list of mappings | required | **Kinds** — the kinds of items, in the overview's order |
| `items` | a list of mappings | required | **Items** — one entry per chip, part or class |

#### `hardware.yaml`: `families`

| Key | Holds | | Meaning |
|---|---|---|---|
| `id` | a string | required | **Id** — the family's key: `summary.family` of its products |
| `generation` | one of `dct3`, `dct4`, `bb5` | required | **Generation** — the generation folder its products live in |
| `name` | a string | required | **Name** — the family's name |
| `what` | a string | required | **What** — what it is, in plain words |

#### `hardware.yaml`: `nodes`

| Key | Holds | | Meaning |
|---|---|---|---|
| `id` | a string | required | **Id** — the node's key: an entry of `summary.nodes`, named by its SoC line or part (`upp`, `rap`, `omap1`) |
| `role` | one of `cellular`, `application`, `auxiliary` | required | **Role** — `cellular` (a family's own node), `application` (an application processor beside it), `auxiliary` (a DSP of its own beside it) |
| `name` | a string | required | **Name** — the node's name |
| `what` | a string | required | **What** — what it is, in plain words |
| `processor` | a mapping | optional | **Processor** — for a second processor beside the board's own nodes (a PDA side, a UI module): where its program comes from and what it is joined by |

#### `hardware.yaml`: `kinds`

| Key | Holds | | Meaning |
|---|---|---|---|
| `id` | a string | required | **Id** — the kind's key |
| `title` | a string | required | **Title** — its heading in the overview |

#### `hardware.yaml`: `items`

| Key | Holds | | Meaning |
|---|---|---|---|
| `id` | a string | required | **Id** — the item's key: what a product's `hardware` list names |
| `kind` | a string | required | **Kind** — a kind of the `kinds` list |
| `name` | a string | required | **Name** — the chip, part or class |
| `names` | a list of strings | required | **Also printed** — other names, markings and spellings the documents and images use |
| `part_numbers` | a list of strings | required | **Part numbers** — Nokia's codes for it, where a parts list prints them |
| `what` | a string | required | **What** — what it is, in plain words |
| `processor` | a mapping | optional | **Processor** — for a part with a program of its own: where its code comes from |
| `note` | a string | optional | **Note** — a remark |
| `evidence` | a string | required | **Evidence** — the evidence tag of the item's being there |
| `source` | a string | required | **Source** — where it is read |
| `products` | a list of strings | required | **Products** — the product types that carry it: written by the generator from the products' `hardware` lists |

#### `hardware.yaml`: `nodes.processor`

| Key | Holds | | Meaning |
|---|---|---|---|
| `isa` | a string | required, may be `null` | **ISA** — the instruction set of its core, where a source names it; `null` where none does |
| `program` | one of `in-package`, `host-loaded`, `on-chip`, `unknown` | required | **Its program** — where its code comes from: `in-package` (a file of the phone's firmware package), `host-loaded` (the phone's software loads it at run time), `on-chip` (a ROM or a memory of its own, in no package), `unknown` |
| `interface` | a string | required | **Interface** — what joins it to the phone's node: the bus, the port or the link |
| `needed_for` | a string | required | **Needed for** — what of the phone depends on it |

#### `hardware.yaml`: `items.processor`

| Key | Holds | | Meaning |
|---|---|---|---|
| `isa` | a string | required, may be `null` | **ISA** — the instruction set of its core, where a source names it; `null` where none does |
| `program` | one of `in-package`, `host-loaded`, `on-chip`, `unknown` | required | **Its program** — where its code comes from: `in-package` (a file of the phone's firmware package), `host-loaded` (the phone's software loads it at run time), `on-chip` (a ROM or a memory of its own, in no package), `unknown` |
| `interface` | a string | required | **Interface** — what joins it to the phone's node: the bus, the port or the link |
| `needed_for` | a string | required | **Needed for** — what of the phone depends on it |

### `corrections.yaml`

At the catalog's root: the corrections to the record that no product folder holds.

| Key | Holds | | Meaning |
|---|---|---|---|
| `schema` | an integer | required | **Schema** — the schema's version: 7 |
| `not_products` | a list of mappings | required | **Not product types** — designators of the record that are not product types |
| `documents_only` | a list of mappings | required | **In the documents only** — product types Nokia's documents cover and no image of the library names |
| `other_platforms` | a list of mappings | required | **Other platforms on the shelves** — product types with packages in the library and no build of a generation the catalog holds |
| `locked_shelves` | a list of mappings | required | **Locked shelves** — the shelves whose packages the census could not open |
| `family_corrections` | a list of mappings | required | **Family-level corrections** — corrections that belong to a family, not to one product |

#### `corrections.yaml`: `not_products`

| Key | Holds | | Meaning |
|---|---|---|---|
| `designator` | a string | required | **Designator** — as the record has it |
| `record_row` | an integer | required | **Row** — the row of the record's manifest (`prior:manifest`) |
| `packages` | an integer | required | **Packages** — packages the record files under it |
| `evidence` | a string | required | **Evidence** — the evidence tag of the finding |
| `finding` | a string | required | **Finding** — why it is not a product type |
| `source` | a string | required | **Source** — where it was found |

#### `corrections.yaml`: `documents_only`

| Key | Holds | | Meaning |
|---|---|---|---|
| `designator` | a string | required | **Designator** — the product type |
| `model` | a string | required | **Model** — its marketing names |
| `radio` | a string | required | **Radio** — its radio system |
| `finding` | a string | required | **Finding** — what the documents say |
| `source` | a string | required | **Source** — where |

#### `corrections.yaml`: `other_platforms`

| Key | Holds | | Meaning |
|---|---|---|---|
| `designator` | a string | required | **Designator** — the product type its shelf is named for |
| `model` | a string | required | **Model** — the model its shelf is named for |
| `platform` | a string | required | **Platform** — the image platform, as far as the census says |
| `finding` | a string | required | **Finding** — what the census found on the shelf |
| `source` | a string | required | **Source** — where |

#### `corrections.yaml`: `locked_shelves`

| Key | Holds | | Meaning |
|---|---|---|---|
| `shelf` | a string | required | **Shelf** — the shelf's file name |
| `packages` | an integer | required | **Packages** — locked packages on it |
| `product_types` | a list of strings | required | **Product types** — the catalog's product types whose model the shelf is named for; empty where none |
| `note` | a string | optional | **Note** — for a shelf no product type answers for: what is known of the model it is named for |
| `source` | a string | required | **Source** — where |

#### `corrections.yaml`: `family_corrections`

| Key | Holds | | Meaning |
|---|---|---|---|
| `family` | a string | required | **Family** — the family it concerns |
| `record` | a string | required | **The record** — what the record says |
| `finding` | a string | required | **The documents** — what the documents say |
| `source` | a string | required | **Source** — the reading |

### `sources.yaml`

At the catalog's root: the sources every statement cites by id, the public ones and the catalog's own unpublished measurements and records, each said as such, in the forms the Sources section above gives.

| Key | Holds | | Meaning |
|---|---|---|---|
| `schema` | an integer | required | **Schema** — the schema's version: 7 |
| `kinds` | a list of mappings | required | **Kinds** — the kinds of source, each described once |
| `sources` | a list of mappings | required | **Sources** — one entry a source, every one cited: the catalog's measurements, the work it started from, its readings, the surveys, the listings, the web pages, then Nokia's service documents |

#### `sources.yaml`: `kinds`

| Key | Holds | | Meaning |
|---|---|---|---|
| `kind` | a string | required | **Kind** — the kind's key: what a source's `kind` names |
| `description` | a string | required | **What it is** — what a source of the kind is, and how a statement cites one |

#### `sources.yaml`: `sources`

| Key | Holds | | Meaning |
|---|---|---|---|
| `id` | a string | required | **Id** — what a statement cites it by: a prefix (`census`, `prior`, `doc`, `reading`, `survey`, `listing`, `web`), `:`, and lower-case letters, digits and `-` (`census:dct4`, `doc:<set>`); unique. In a citation what follows the id names the part, the set and page, or the row (`census:dct4 core`, `doc:<set>/<chapter> p. N`, `prior:manifest row 129`) |
| `kind` | a string | required | **Kind** — a kind of the `kinds` list; the `doc:` sources, and they alone, are of the kind `service-documents` |
| `title` | a string | required | **Title** — what it is called: a measurement's name, a web page's title, a set of Nokia's service documents by the models and the product types it covers |
| `publisher` | a string | optional | **Publisher** — who published it, where someone did (`Nokia`) |
| `url` | a string | optional | **Address** — a web page's address, `http(s)` |
| `archived` | a string | optional | **Archive copy** — the Internet Archive's capture that was read, where the page survives only there |
| `read` | a string | optional | **Read on** — the day a web page was read, `YYYY-MM-DD`: with `url`, and only with it |
| `date` | a string | optional | **Date** — the day a measurement or a reading was made, `YYYY-MM-DD` |
| `designators` | a list of strings | optional | **Product types** — a set of service documents' product types, as its name lists them |
| `description` | a string | optional | **What it holds** — what the source holds, and how it was read or measured |

<!-- @generated end products-schema -->

## Changing the schema

A new key, a new value of a fixed set or a new file is a change to `schema.rs`, to
this page's prose where the meaning needs words, and to every file it touches, in one commit. A change that files of
the old version cannot be read under raises the version every file carries and the release's major number
(Releases).
