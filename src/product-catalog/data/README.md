<!-- SPDX-License-Identifier: MPL-2.0 -->

# The product catalog's data

One folder for every Nokia product type of three firmware generations — DCT-4, BB5 and DCT-3 — holding what is known
about it as facts: what it is, its account and specification, its pictures, its silicon, memory, parts and boards, its
firmware, and what is still open. Every fact carries an evidence tag and a source.
[The catalog browser](../apps/ngfxe-catalog-browser/README.md) shows it; the licence and the pictures' terms are on
the front page.

It is an engineering inventory: part names and order codes, sizes, clocks, signal names, page references, digests. It
holds no Nokia document, no firmware byte, no cipher or key, and nothing of a handset's security areas (of BB5's, a
partition's name only); a statement quotes a document briefly where it rests on its words.

## How it is laid out

```text
README.md             this page: the layout, how to read a folder, the counts, the coverage, the corrections
SCHEMA.md             the schema of every YAML file, and how a source is cited
OVERVIEW.md           the catalog read across: every chip and part, and how they combine
sources.yaml          the sources every statement cites by id, published or the catalog's own
hardware.yaml         the hardware inventory: every chip, part and class
corrections.yaml      what the catalog corrects in the record that no product folder holds
index.yaml            every product type's summary and what is derived of it (generated)
dct4/                 a generation: the firmware's image platform
  README.md           the generation and its counts
  family-upp.md       a family's page, where one is written (dct4/ has family-upp.md and family-tiku.md)
  6230-rh12/          a product type: <model>-<designator>
    facts.yaml        its facts: the summary, the account, the specification, the pictures' records, identity,
                      silicon, memory, parts, boards, firmware, the hardware it carries, open questions, sources
    builds.yaml       its firmware builds in the library: digests, names and numbers only
bb5/                  the BB5 generation, laid out the same (n95-rm159/, 6630-rm1/, ...)
dct3/                 the DCT-3 generation, laid out the same (3310-nhm5/, 9110-rae2/, ...)
```

- **One folder per product type.** The type designator is the key (`RH-12`). The folder is named by the marketing
  model, then the designator, in lower case (`6230-rh12`, `2220-slide-rm590`). A type sold under several names takes
  the first, and `summary.names` lists the others. A regional variant with a designator of its own has its own folder.
- **The folder above is the generation**: the firmware's image platform, as the firmware census classifies a package
  ([`dct3/`](dct3/README.md), [`dct4/`](dct4/README.md), [`bb5/`](bb5/README.md)). A product type is filed where its
  images put it, not where a library holds it: the DCT-4 phones found in the BB5 and DCT-3 libraries are under
  `dct4/`, the five Juno phones (shipped in BB5's containers) under `bb5/`. The family and Nokia's own label
  (`DCT4.5`, `BB5.0`) are fields, not folders. A product of no platform the census reads has no folder: it is a row of
  `corrections.yaml`, listed under [Other platforms on the shelves](#other-platforms-on-the-shelves).
- **The YAML is the source.** `facts.yaml` and `builds.yaml` are written by hand or by a pass over the documents and
  the library, `hardware.yaml` and `sources.yaml` by hand. `index.yaml`, the tables of these pages and each inventory
  item's `products` list are generated from them ([Changing it](#changing-it)).

## How to read a folder

Read a product type in [the catalog browser](../apps/ngfxe-catalog-browser/README.md), or in its folder:
`facts.yaml` holds the cells section by section, `builds.yaml` the builds.

- **Every statement carries its evidence tag and its source.** The tag says how it is known
  ([the tags](SCHEMA.md#a-fact)). The source is an id of [`sources.yaml`](sources.yaml) with the part it means: a
  document's set, chapter and PDF page, a part of a measurement, a row, a web page, or another cell of the catalog
  (`doc:rh30/02-rh30-parts p. 11`, `census:dct4 core`, `prior:matrix row E60 RM-49`;
  [the rules](SCHEMA.md#sources)).
- **A cell keeps every statement.** Alternatives by hardware id, a second reading, two documents that disagree: none
  is reduced to one value. `open_questions.conflicts` names each conflict and says which side is the record's.
- **The summary** (and `index.yaml`) is the catalog's short reading of the cells, for finding and sorting; the cells
  are the facts.
- **When it was announced and released** (`identity.announced`, `identity.released`): each date as precisely as its
  source gives it (`2003-06-17`, `2003-06`, `2003-Q2`, `2003`), with the address it was read at and the day. A
  variant with no date of its own shows its model's. An expected date is no release; "unknown" means no source said
  ([the rules](SCHEMA.md#a-date)).
- **What the images say stands beside what the documents say.** A statement that begins "by the images" was read by
  the firmware census in the product's own builds (`census:dct4`, `census:dct4-other`, `census:bb5`, `census:dct3`).
  It never replaces a document's statement; where the two disagree, `open_questions.conflicts` says so.
- **A BB5 or DCT-3 product type says how deep its firmware facts go** (`summary.depth`): `full`, every package of the
  type read; `sampled`, one to four of its packages read; `listed`, the archive's names alone. The DCT-4 library was
  read whole, and its product types carry no depth.
- **The catalog supersedes the record where they differ.** The record — the library's manifest (`prior:manifest`),
  a hardware matrix read from parts lists (`prior:matrix`) and the earlier surveys (`prior:work`) — is not edited.
  What the documents and the images correct in it is listed under
  [Corrections to the record](#corrections-to-the-record) and in each product's `open_questions.conflicts`.

## Where the facts come from

| Source | What it gives | Cited as |
|---|---|---|
| Nokia's service documents: service manuals, parts lists, schematics, bulletins | identity, silicon, memory, parts and boards, read product type by product type | `reading:dct4`, `reading:bb5`, `reading:dct3`; a page by its document set (`doc:…`) |
| the firmware census | every build (a digest, the version and date as the image spells them, the accepted ASIC ids, the DSP programs) and the firmware cells: the core by what the code does, the hardware block table, the RAM, the flash parts, the drivers and self-tests | `census:dct4`, `census:dct4-other`, `census:bb5`, `census:dct3` |
| the record the catalog started from | the DCT-4 library's manifest, a hardware matrix read from parts lists, earlier surveys | `prior:manifest`, `prior:matrix`, `prior:work` |
| public web pages | the account, the specification, the dates | each listed once in the folder's `sources.web` |
| Nokia's published pictures | the pictures | each picture's record in `photos` |

The census read the DCT-4 library whole, but for its [locked shelves](#locked-shelves), and the DCT-3 collection whole;
of the BB5 library it read 51 product types in full, 152 from samples and one from its listing alone. It read a second
shelf of DCT-4 firmware from public archives whole too (`census:dct4-other`): its GSM and TDMA builds are listed with
the library's, and the builds of its CDMA flash-file sets, whose identity blocks mostly name the first product of their
software line, are listed under no product type. A phone whose account is not written holds `[U]` in its `about` and
`spec` cells.

**The pictures** are display copies of every product picture Nokia published, the lead first, each recorded with where
it was found ([the rules](SCHEMA.md#the-pictures)). They are kept in ngfxe-assets, in `product-catalog/`, and are not
the project's own: each is an entry of the assets' `ATTRIBUTION.yaml`, and
[the assets' notice](https://github.com/defteame/ngfxe-assets/blob/main/NOTICE.md) says whose they are and how to ask
for one's removal.

## Counts

<!-- @generated begin products-counts: `cargo xtask catalog gen` -->
467 product types. The firmware census read 1703 distinct builds for 403 of them (2039 rows: a shared build is listed under each type it serves); 30 with their packages on locked shelves, 17 with packages and no build read, 17 with no firmware in the library. The record's manifest and the other libraries' listings count 9950 packages.

| Family | Product types | Car phones and terminals | With an application processor | With an auxiliary DSP | With builds | Build rows |
|---|---:|---:|---:|---:|---:|---:|
| `dct3` `mad` | 40 | 2 | 1 | 1 | 32 | 127 |
| `dct4` `upp` | 180 | 6 | 7 | 2 | 142 | 780 |
| `dct4` `wd2` | 14 | 1 | 0 | 1 | 14 | 157 |
| `dct4` `tiku` | 28 | 0 | 0 | 0 | 19 | 147 |
| `dct4` `unknown` | 1 | 1 | 0 | 0 | 1 | 2 |
| `bb5` `rap` | 199 | 0 | 37 | 0 | 190 | 810 |
| `bb5` `juno` | 5 | 0 | 0 | 0 | 5 | 16 |
| **all** | 467 | 10 | 45 | 4 | 403 | 2039 |

Service documents behind the cells: full 400, partial 24, sibling 17, none 26.

Photos: 156 product types with pictures of their own, 669 pictures (Nokia press photo 342, picture from Nokia's site 327); 67 showing a related product type's (`same_as`); 244 none.
<!-- @generated end products-counts -->

## The products

**`index.yaml`** is every product type as data: its summary, the first day each date can mean (`announced_from`,
`released_from`), the hardware it carries, its conflicts, questions and wholly unknown cells. **The catalog browser** is
the table to read it in: any column, sorted, filtered, grouped. The counts above and the coverage below are generated
from it.

## Coverage

How much of the schema the documents and the images fill, cell by cell:

<!-- @generated begin products-coverage: `cargo xtask catalog gen` -->
| Section | Cells | With a statement | of which partly unknown | Unknown |
|---|---:|---:|---:|---:|
| The account | 3171 | 440 | 1 | 2731 |
| The specification | 8090 | 987 | 1 | 7103 |
| Identity | 4680 | 4342 | 226 | 338 |
| Silicon | 3804 | 3591 | 669 | 213 |
| Memory and media | 2375 | 2090 | 163 | 285 |
| Parts | 6538 | 5903 | 302 | 635 |
| Boards and hardware-id variants | 1007 | 637 | 53 | 370 |
| Firmware | 5008 | 4988 | 0 | 20 |
| **all** | 34673 | 22978 | 1415 | 11695 |

46816 statements in all. A cell is unknown when it holds nothing but `[U]` statements. The firmware section's cells beyond the census's and the record's are there only for the product types whose builds the census read.
<!-- @generated end products-coverage -->

## Corrections to the record

What Nokia's documents and the libraries' images correct in the record: the library's manifest (`prior:manifest`), the
hardware matrix it joins (`prior:matrix`) and the earlier surveys (`prior:work`). The record is not edited; each row
below is a correction of it. The census settled the designators (which spellings the images carry, which rows are no
product), found the shelves of other platforms and the locked shelves, and raised conflicts of its own, listed last.
A product of **another platform** — a phone on an Infineon chip set, a pre-DCT-3 product, an accessory's firmware —
is a row here with what the library holds of it, not a folder: the catalog's folders are the three image platform
generations.

<!-- @generated begin products-corrections: `cargo xtask catalog gen` -->

### Designators of the record that are not product types

| Designator | Record row | Packages | Finding | Evidence | Source |
|---|---:|---:|---|---|---|
| `RM-110` | 189 | 22 | not a product type: no package, manifest or image names it; '110' is an infix of the TIKU flash files' names ('rm72_73_110...'), and the row is the 6230i's builds from 03.46 on, whose dates name their month and which the strict identity grammars did not read | `[D]` | census:dct4 versions, against prior work; survey:tiku-wd2; reading:dct4 |
| `NHM-05` | 187 | 1 | not a product type: no image, manifest or path of the library names it; it is a string of flash file names ('nhm1_05...') of the 6650 (NHM-1) | `[D]` | census:dct4 designators the images name; reading:dct4 |
| `NMM-04` | 188 | 1 | not a product type: no image, manifest or path of the library names it; it is a string of flash file names ('nmm3_04...') of the 7600 (NMM-3) | `[D]` | census:dct4 designators the images name; reading:dct4 |

### Rows of the record that are one product type

| Product | Key designator | Also written | Why | Evidence | Source |
|---|---|---|---|---|---|
| [3310](dct3/3310-nhm5/facts.yaml) | `NHM-5` | `'NHM-5NX' and 'NHM-5NY': the transceiver variants the manual and the files' names carry (nhm5nx, nhm5ny); the images name NHM-5` | one product type here | `[C:fw]` | reading:dct3 |
| [3390](dct3/3390-npb1/facts.yaml) | `NPB-1` | `NPB-1NB` | the 3390's manual and its archive ('doc:npb1b') print NPB-1NB; the images and the packages' names spell NPB-1 | `[C:fw]` | reading:dct3; census:dct3 against prior work and the readings |
| [9110](dct3/9110-rae2/facts.yaml) | `RAE-2` | `'RAE-2NA', 'RAE-2NP' and 'RAE-2NS': the census reads them from the file names of the 9110's PDA software; not product types` | folded into RAE-2: the PDA software in three languages | `[D]` | census:dct3 the DCT-3 folder, product types |
| [1220](dct4/1220-nkc1/facts.yaml) | `NKC-1` | `NKC-1X` | the manual and its archive are titled NKC-1X; the library's product type reads NKC-1 (prior:manifest row 108) | `[C:fw]` | reading:dct4 (#150); reading:dct4 row 108 |
| [1220](dct4/1220-nkc1/facts.yaml) | `NKC-1` | `the images, manifests and paths of the library name 'NKC-1' and never 'NKC-1X'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2220](dct4/2220-rh40/facts.yaml) | `RH-40` | `the builds' identity field spells the type 'RH40+42'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2220](dct4/2220-rh42/facts.yaml) | `RH-42` | `the builds' identity field spells the type 'RH40+42'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2260](dct4/2260-rh39/facts.yaml) | `RH-39` | `the builds' identity field spells the type 'RH39+41'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2260](dct4/2260-rh41/facts.yaml) | `RH-41` | `the builds' identity field spells the type 'RH39+41'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2600 classic](dct4/2600-classic-rm341/facts.yaml) | `RM-341` | `the builds' identity field spells the type 'RM-340'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2610](dct4/2610-rh86/facts.yaml) | `RH-86` | `the builds' identity field spells the type 'RH-86_87'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2610](dct4/2610-rh87/facts.yaml) | `RH-87` | `the builds' identity field spells the type 'RH-86_87'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2630](dct4/2630-rm299/facts.yaml) | `RM-299` | `the builds' identity field spells the type 'RM-298'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2660](dct4/2660-rm293/facts.yaml) | `RM-293` | `the builds' identity field spells the type 'RM-292'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2680 slide](dct4/2680-slide-rm392/facts.yaml) | `RM-392` | `the builds' identity field spells the type 'RM-392', 'RM-500'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2760](dct4/2760-rm259/facts.yaml) | `RM-259` | `the builds' identity field spells the type 'RM-258'` |  | `[C:fw]` | census:dct4 designators the images name |
| [3200](dct4/3200-rh30/facts.yaml) | `RH-30` | `the builds' identity field spells the type 'RH-30/31'` |  | `[C:fw]` | census:dct4 designators the images name |
| [3200](dct4/3200-rh31/facts.yaml) | `RH-31` | `the builds' identity field spells the type 'RH-30/31'` |  | `[C:fw]` | census:dct4 designators the images name |
| [3220b](dct4/3220b-rh49/facts.yaml) | `RH-49` | `the builds' identity field spells the type 'RH-37'` |  | `[C:fw]` | census:dct4 designators the images name |
| [3510](dct4/3510-nhm8/facts.yaml) | `NHM-8` | `NHM-8NX` | the L3/L4 manual is titled NHM-8NX, the L2 manual 'Nokia 3510 NHM-8'; the library's packages are filed under NHM-8 (prior:manifest row 1) | `[C:fw]` | reading:dct4 (#160); reading:dct4 row 1 |
| [3510](dct4/3510-nhm8/facts.yaml) | `NHM-8` | `the images, manifests and paths of the library name 'NHM-8' and never 'NHM-8NX'` |  | `[C:fw]` | census:dct4 designators the images name |
| [3520](dct4/3520-rh21/facts.yaml) | `RH-21` | `the builds' identity field spells the type 'RH-14'` |  | `[C:fw]` | census:dct4 designators the images name |
| [3585i](dct4/3585i-npd4aw/facts.yaml) | `NPD-4AW` | `NPD-4` | the manual is written for 'NPD-4 (Model 3585i)' and gives NPD-4AW as its sales type; the library's packages are filed under NPD-4AW (prior:manifest row 23) | `[C:fw]` | reading:dct4 row 172; reading:dct4 row 23 |
| [3585i](dct4/3585i-npd4aw/facts.yaml) | `NPD-4AW` | `not settled by the census: no image of this product type was read (a locked shelf)` |  | `[C:run]` | census:dct4 designators the images name |
| [5100](dct4/5100-npm6/facts.yaml) | `NPM-6` | `the builds' identity field spells the type 'NPM-6', 'NPM-6X'` |  | `[C:fw]` | census:dct4 designators the images name |
| [5100](dct4/5100-npm6u/facts.yaml) | `NPM-6U` | `the builds' identity field spells the type 'NPM-6'` |  | `[C:fw]` | census:dct4 designators the images name |
| [5100](dct4/5100-npm6x/facts.yaml) | `NPM-6X` | `the builds' identity field spells the type 'NPM-6X', 'NPM-6'` |  | `[C:fw]` | census:dct4 designators the images name |
| [5140](dct4/5140-npl4/facts.yaml) | `NPL-4` | `the builds' identity field spells the type 'NPL-5'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6020b](dct4/6020b-rm31/facts.yaml) | `RM-31` | `the builds' identity field spells the type 'RM-30'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6021](dct4/6021-rm95/facts.yaml) | `RM-95` | `the builds' identity field spells the type 'RM-94'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6030](dct4/6030-rm74/facts.yaml) | `RM-74` | `the builds' identity field spells the type 'RM-74_75', 'RM74'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6030](dct4/6030-rm75/facts.yaml) | `RM-75` | `the builds' identity field spells the type 'RM-74_75', 'RM225'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6030b](dct4/6030b-rm225/facts.yaml) | `RM-225` | `the builds' identity field spells the type 'RM225'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6060](dct4/6060-rh73/facts.yaml) | `RH-73` | `the builds' identity field spells the type 'RH-73_74'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6060](dct4/6060-rh97/facts.yaml) | `RH-97` | `the builds' identity field spells the type 'RH-97_98'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6061](dct4/6061-rh74/facts.yaml) | `RH-74` | `the builds' identity field spells the type 'RH-73_74'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6061](dct4/6061-rh98/facts.yaml) | `RH-98` | `the builds' identity field spells the type 'RH-97_98'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6070b](dct4/6070b-rm167/facts.yaml) | `RM-167` | `the builds' identity field spells the type 'RM-166'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6101b](dct4/6101b-rm77/facts.yaml) | `RM-77` | `the builds' identity field spells the type 'RM-76'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6102i](dct4/6102i-rm162/facts.yaml) | `RM-162` | `the builds' identity field spells the type 'RM-161'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6360](dct4/6360-npw2nx/facts.yaml) | `NPW-2NX` | `NPW-2` | the spelling the 6360's packages and images carry: the 01.59 build's identity block names NPW-2 and the packages' names spell it (npw2_159.exe, NPW-2_dp_v_3.0_mcu_sw_1.59.exe and the rest); no package or image names NPW-2NX | `[C:fw]` | census:dct4-other designators the images name |
| [6500](dct4/6500-nhl6u/facts.yaml) | `NHL-6U` | `the builds' identity field spells the type 'NHL-6', 'NSB-9'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6590](dct4/6590-nsm9dx/facts.yaml) | `NSM-9DX` | `NSM-9` | the spelling the 6590's packages and images carry: their product-type files and the identity blocks of 40.44 and 40.55 name NSM-9; none names NSM-9DX | `[C:fw]` | census:dct4-other designators the images name |
| [6610](dct4/6610-nhl4u/facts.yaml) | `NHL-4U` | `the builds' identity field spells the type 'NHL-4'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6820](dct4/6820-rh26/facts.yaml) | `RH-26` | `the builds' identity field spells the type 'NHL-9'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6822](dct4/6822-rm68/facts.yaml) | `RM-68` | `the builds' identity field spells the type 'RM-69'` |  | `[C:fw]` | census:dct4 designators the images name |
| [8910](dct4/8910-nhm4/facts.yaml) | `NHM-4` | `NHM-4N` | the documents know NHM-4 (8910) and NHM-4NX (8910i) only; NHM-4N is the name of one netmonitor package the library files as an 8910 -- which of the two it is, the census decides (prior:manifest row 170) | `[S]` | reading:dct4 (#170); prior:manifest row 170 |
| [8910](dct4/8910-nhm4/facts.yaml) | `NHM-4` | `not settled by the census: no image of this product type was read (no shelf in the library root)` |  | `[C:run]` | census:dct4 designators the images name |
| [8910](dct4/8910-nhm4/facts.yaml) | `NHM-4` | `settled for the 8910 by the second shelf's census: its packages and images name NHM-4` | the 8910's packages name NHM-4 in their product-type files, and the images of 03.59, 04.02 and 04.03 name it; no package or image read names NHM-4N | `[C:fw]` | census:dct4-other designators the images name |
| [9300b](dct4/9300b-ra4/facts.yaml) | `RA-4` | `the builds' identity field spells the type 'RAE-6'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6670](dct4/6670-rh67/facts.yaml) | `RH-67` | `the builds' identity field spells the type 'RH-51'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6670b](dct4/6670b-rh68/facts.yaml) | `RH-68` | `the builds' identity field spells the type 'RH-51'` |  | `[C:fw]` | census:dct4 designators the images name |
| [7610b](dct4/7610b-rh52/facts.yaml) | `RH-52` | `the builds' identity field spells the type 'RH-51'` |  | `[C:fw]` | census:dct4 designators the images name |
| [7650](dct4/7650-nhl2na/facts.yaml) | `NHL-2NA` | `NHL-2` | one phone under two designators: the L3/L4 manual prints NHL-2NA, the L1/L2 manual, the repair hints and the schematics NHL-2; no document states a difference; the library's packages are filed under NHL-2NA (prior:manifest row 182) | `[C:fw]` | reading:dct4 |
| [7650](dct4/7650-nhl2na/facts.yaml) | `NHL-2NA` | `the images, manifests and paths of the library name 'NHL-2NA' and never 'NHL-2'` |  | `[C:fw]` | census:dct4 designators the images name |
| [N-Gage QD](dct4/n-gage-qd-rh47/facts.yaml) | `RH-47` | `the builds' identity field spells the type 'RH-47 POS', 'RH-47'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6170](dct4/6170-rm47/facts.yaml) | `RM-47` | `the builds' identity field spells the type 'RM47_-48', 'RM8_-9'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6170](dct4/6170-rm85/facts.yaml) | `RM-85` | `the builds' identity field spells the type 'RM47_-48', 'RM8_-9'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6170b](dct4/6170b-rm48/facts.yaml) | `RM-48` | `the builds' identity field spells the type 'RM47_-48', 'RM8_-9'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6230](dct4/6230-rh12/facts.yaml) | `RH-12` | `the builds' identity field spells the type 'RH12_28_-'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6230b](dct4/6230b-rh28/facts.yaml) | `RH-28` | `the builds' identity field spells the type 'RH12_28_-'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6230i](dct4/6230i-rm72/facts.yaml) | `RM-72` | `the builds' identity field spells the type 'RM72_73_-'` |  | `[C:fw]` | census:dct4 designators the images name |
| [6230i](dct4/6230i-rm73/facts.yaml) | `RM-73` | `the builds' identity field spells the type 'RM72_73_-'` |  | `[C:fw]` | census:dct4 designators the images name |
| [7270](dct4/7270-rm8/facts.yaml) | `RM-8` | `the builds' identity field spells the type 'RM47_-48', 'RM8_-9'` |  | `[C:fw]` | census:dct4 designators the images name |
| [7270](dct4/7270-rm9/facts.yaml) | `RM-9` | `the builds' identity field spells the type 'RM47_-48', 'RM8_-9'` |  | `[C:fw]` | census:dct4 designators the images name |
| [7280](dct4/7280-rm14/facts.yaml) | `RM-14` | `the builds' identity field spells the type 'RM14_34_-'` |  | `[C:fw]` | census:dct4 designators the images name |
| [7280](dct4/7280-rm34/facts.yaml) | `RM-34` | `the builds' identity field spells the type 'RM14_34_-'` |  | `[C:fw]` | census:dct4 designators the images name |
| [7380](dct4/7380-rm111/facts.yaml) | `RM-111` | `the builds' identity field spells the type 'RM111_-'` |  | `[C:fw]` | census:dct4 designators the images name |
| [8800](dct4/8800-rm13/facts.yaml) | `RM-13` | `the builds' identity field spells the type 'RM13_-', 'RM13_33_-'` |  | `[C:fw]` | census:dct4 designators the images name |
| [8801](dct4/8801-rm33/facts.yaml) | `RM-33` | `the builds' identity field spells the type 'RM13_-', 'RM13_33_-'` |  | `[C:fw]` | census:dct4 designators the images name |
| [2730 classic](bb5/2730-classic-rm579/facts.yaml) | `RM-579` | `the builds' identity field spells the type 'RM-578'` |  | `[C:fw]` | census:bb5 versions |
| [3120 classic](bb5/3120-classic-rm365/facts.yaml) | `RM-365` | `the builds' identity field spells the type 'RM-364'` |  | `[C:fw]` | census:bb5 versions |
| [3500 classic](bb5/3500-classic-rm273/facts.yaml) | `RM-273` | `the builds' identity field spells the type 'RM-272'` |  | `[C:fw]` | census:bb5 versions |
| [3710 fold](bb5/3710-fold-rm510/facts.yaml) | `RM-510` | `the builds' identity field spells the type 'RM-509'` |  | `[C:fw]` | census:bb5 versions |
| [5200](bb5/5200-rm181/facts.yaml) | `RM-181` | `the builds' identity field spells the type 'RM-174'` |  | `[C:fw]` | census:bb5 versions |
| [5220 XpressMusic](bb5/5220-xpressmusic-rm410/facts.yaml) | `RM-410` | `the builds' identity field spells the type 'RM-411'` |  | `[C:fw]` | census:bb5 versions |
| [5300](bb5/5300-rm147/facts.yaml) | `RM-147` | `the builds' identity field spells the type 'RM-146'` |  | `[C:fw]` | census:bb5 versions |
| [5310 XpressMusic](bb5/5310-xpressmusic-rm304/facts.yaml) | `RM-304` | `the builds' identity field spells the type 'RM-303'` |  | `[C:fw]` | census:bb5 versions |
| [5610 XpressMusic](bb5/5610-xpressmusic-rm279/facts.yaml) | `RM-279` | `the builds' identity field spells the type 'RM-242'` |  | `[C:fw]` | census:bb5 versions |
| [6086](bb5/6086-rm188/facts.yaml) | `RM-188` | `the builds' identity field spells the type 'RM-188', 'RM-260'` |  | `[C:fw]` | census:bb5 versions |
| [6086](bb5/6086-rm260/facts.yaml) | `RM-260` | `the builds' identity field spells the type 'RM-188', 'RM-260'` |  | `[C:fw]` | census:bb5 versions |
| [6136](bb5/6136-rm106/facts.yaml) | `RM-106` | `the builds' identity field spells the type 'RM-199'` |  | `[C:fw]` | census:bb5 versions |
| [6233](bb5/6233-rm145/facts.yaml) | `RM-145` | `the builds' identity field spells the type 'RM123_145_-'` |  | `[C:fw]` | census:bb5 versions |
| [6234](bb5/6234-rm123/facts.yaml) | `RM-123` | `the builds' identity field spells the type 'RM123_145_-'` |  | `[C:fw]` | census:bb5 versions |
| [6282](bb5/6282-rm79/facts.yaml) | `RM-79` | `the builds' identity field spells the type 'RM-78'` |  | `[C:fw]` | census:bb5 versions |
| [6300](bb5/6300-rm222/facts.yaml) | `RM-222` | `the builds' identity field spells the type 'RM-217'` |  | `[C:fw]` | census:bb5 versions |
| [6301](bb5/6301-rm322/facts.yaml) | `RM-322` | `the builds' identity field spells the type 'RM-323', 'RM-322'` |  | `[C:fw]` | census:bb5 versions |
| [6301](bb5/6301-rm323/facts.yaml) | `RM-323` | `the builds' identity field spells the type 'RM-323', 'RM-322'` |  | `[C:fw]` | census:bb5 versions |
| [7230](bb5/7230-rm604/facts.yaml) | `RM-604` | `the builds' identity field spells the type 'RM-598'` |  | `[C:fw]` | census:bb5 versions |
| [7310 Supernova](bb5/7310-supernova-rm378/facts.yaml) | `RM-378` | `the builds' identity field spells the type 'RM-379'` |  | `[C:fw]` | census:bb5 versions |
| [7500 Prism](bb5/7500-prism-rm250/facts.yaml) | `RM-250` | `the builds' identity field spells the type 'RM-249'` |  | `[C:fw]` | census:bb5 versions |
| [C2-01](bb5/c2-01-rm722/facts.yaml) | `RM-722` | `the builds' identity field spells the type 'RM-721'` |  | `[C:fw]` | census:bb5 versions |
| [C5-03](bb5/c5-03-rm697/facts.yaml) | `RM-697` | `the builds' identity field spells the type 'RM-719', 'RM-697'` |  | `[C:fw]` | census:bb5 versions |
| [E66](bb5/e66-rm345/facts.yaml) | `RM-345` | `the builds' identity field spells the type 'RM-343'` |  | `[C:fw]` | census:bb5 versions |
| [E66](bb5/e66-rm420/facts.yaml) | `RM-420` | `the builds' identity field spells the type 'RM-343'` |  | `[C:fw]` | census:bb5 versions |
| [E71](bb5/e71-rm357/facts.yaml) | `RM-357` | `the builds' identity field spells the type 'RM-346'` |  | `[C:fw]` | census:bb5 versions |
| [E71](bb5/e71-rm407/facts.yaml) | `RM-407` | `the builds' identity field spells the type 'RM-346'` |  | `[C:fw]` | census:bb5 versions |
| [E75](bb5/e75-rm413/facts.yaml) | `RM-413` | `the builds' identity field spells the type 'RM-412'` |  | `[C:fw]` | census:bb5 versions |
| [N80](bb5/n80-rm91/facts.yaml) | `RM-91` | `the builds' identity field spells the type 'RM-91', 'RM-92'` |  | `[C:fw]` | census:bb5 versions |
| [N80](bb5/n80-rm92/facts.yaml) | `RM-92` | `the builds' identity field spells the type 'RM-91', 'RM-92'` |  | `[C:fw]` | census:bb5 versions |

### In Nokia's documents, named by no image of the library

| Designator | Model | Radio | The documents | Source |
|---|---|---|---|---|
| `RM-124` | 2855 / 2855i | CDMA | TIKUEDGE v2.0 LF C027 GZG289 + UEMEK v2.0, discrete SDRAM, a 256 Mbit NOR | reading:dct4; prior:matrix ('doc:rm124') |

### Other platforms on the shelves

| Designator | Model | Platform | The census | Source |
|---|---|---|---|---|
| `NAM-1` | 3610 | DCT-3 | four packages on its shelf of the DCT-4 library: DCT-3 installers, their flash files not Phoenix containers; the DCT-3 collection holds none of it and no reading read its documents (its archive holds schematics only), so it has no dct3/ folder | census:dct4 other platforms; census:dct3 the DCT-3 folder; reading:dct3 |
| `NHE-1` | 2110 | older | three packages on its shelf, no flash image a reader identifies | census:dct4 other platforms |
| `NHE-4` | 2110i | older | one package on its shelf, no flash image a reader identifies | census:dct4 other platforms |
| `RH-125` | 1616 | later | 49 packages on its shelf: they open, and no file in them is a flash image the readers know | census:dct4 other platforms |
| `RM-647` | 1280 | later | 13 packages on its shelf: they open, and no file in them is a flash image the readers know | census:dct4 other platforms |
| `RM-653` | 1800 | later | 24 packages on its shelf: they open, and no file in them is a flash image the readers know | census:dct4 other platforms |
| `RM-607` | C1-01 / C1-03 | other: Infineon X-GOLD 213 by the documents | flat files with a version block naming the product, no Phoenix container: kept as images of another generation, not builds (3 packages read); the documents: an X-GOLD 213 single chip with the RF, PMU and FM on the die (reading:bb5) | census:bb5 image platform, product types; reading:bb5 |
| `RM-608` | C1-01 / C1-03 | other: Infineon X-GOLD 213 by the documents | as RM-607 (one L1/L2 manual and one schematic set for both types): flat files with a version block, no Phoenix container | census:bb5 image platform, product types; reading:bb5 |
| `RM-704` | C2-00 | other: Infineon X-GOLD 213 by the documents | flat files with a version block, no Phoenix container; the documents: an X-GOLD 213 'Quantum' engine, dual SIM (reading:bb5) | census:bb5 image platform, product types; reading:bb5 |
| `RM-799` | Asha 201 | other: Infineon X-GOLD 213 by the documents | its one package is a RAR archive, which the census does not open; the documents: an X-GOLD 213 class (reading:bb5) | census:bb5 what did not open, product types; reading:bb5 |
| `RM-689` | C1-00 | unknown (Series 30; a single chip supposed) | flat files with a version block, no Phoenix container; no document names its chip (an L1/L2 manual only) | census:bb5 image platform, product types; reading:bb5 |
| `RM-643` | C1-02 | unknown (Series 40) | its staged packages open to nothing a reader identifies as a platform; no document names its chip (an L1/L2 manual only) | census:bb5 image platform, product types; reading:bb5 |
| `RM-713` | X1-01 | unknown (Series 30, dual SIM) | flat files with a version block, no Phoenix container; no document names its chip (an L1/L2 manual only) | census:bb5 image platform, product types; reading:bb5 |
| `RM-732` | X1-00 | unknown (Series 30) | flat files with a version block, no Phoenix container; no document names its chip (an L1/L2 manual only) | census:bb5 image platform, product types; reading:bb5 |
| `NHE-8` | 3110 | older: DCT-2 by its own manual | two packages (7.11, 8.50): a version block over code that is not ARM's, recorded with its identity and no platform; the manual: 'DCT2 core technology' -- a Hitachi H8/3001, a DSP and a system ASIC | census:dct3 the DCT-3 folder, MCU images; reading:dct3 |
| `NME-2X` | 6080 / 6081 (NME-2) | older: a car phone of the generation before DCT-3 | one flash file twice and a service-software installer: a version block over code that is not ARM's; the documents: a Hitachi H8/536, an AT&T DSP1616 with its own ROM and a system ASIC | census:dct3 the DCT-3 folder, MCU images; reading:dct3 |
| `RAE-1` | 9000 / 9000i | older: the 9000 Communicator's PDA software | two PDA software updates (GEOS files, a batch file for RAE1SERV): no flash image a reader identifies; the documents: a Hitachi H8 engine and an Intel 386-class PDA system chip | census:dct3 the DCT-3 folder; reading:dct3 |
| `HF-20` | car kit | not a phone: a car kit's firmware | two packages (3.360, 4.450): images no platform claims | census:dct3 the DCT-3 folder; reading:dct3 |
| `NHC-1XN` | unknown | unknown: two images of the 'crypted V' form | two files of 267,284 bytes, enciphered: no profile serves the form; no service archive and no row of the hardware matrix carries the designator | census:dct3 the DCT-3 folder; reading:dct3 |

### Locked shelves

| Shelf | Packages | The catalog's product types of that model | Source |
|---|---:|---|---|
| `3105.zip` | 37 | `RH-48` | census:dct4 out-of-scope packages |
| `3125.zip` | 9 | `RH-61` | census:dct4 out-of-scope packages |
| `3152.zip` | 1 | `RM-61` | census:dct4 out-of-scope packages |
| `3155i.zip` | 1 | `RM-41` | census:dct4 out-of-scope packages |
| `3205.zip` | 18 | `RM-11` | census:dct4 out-of-scope packages |
| `3585.zip` | 9 | `NPD-1`, `NPD-1AW` | census:dct4 out-of-scope packages |
| `3585i.zip` | 2 | `NPD-4AW` | census:dct4 out-of-scope packages |
| `3586.zip` | 7 | `RH-44` | census:dct4 out-of-scope packages |
| `3586i.zip` | 2 | `RH-44` | census:dct4 out-of-scope packages |
| `6012.zip` | 3 | `RM-20` | census:dct4 out-of-scope packages |
| `6015.zip` | 4 | `RH-55` | census:dct4 out-of-scope packages |
| `6152.zip` | 1 | `RM-96` | census:dct4 out-of-scope packages |
| `6155.zip` | 5 | `RM-59` | census:dct4 out-of-scope packages |
| `6165.zip` | 1 | none — no service document was read and no source names its type designator | census:dct4 out-of-scope packages |
| `6225.zip` | 27 | `RH-27` | census:dct4 out-of-scope packages |
| `6235.zip` | 14 | `RM-60` | census:dct4 out-of-scope packages |
| `6255.zip` | 21 | `RM-19` | census:dct4 out-of-scope packages |
| `6265.zip` | 1 | `RM-66` | census:dct4 out-of-scope packages |
| `6268.zip` | 3 | `RM-66` | census:dct4 out-of-scope packages |
| `6276.zip` | 1 | none — no service document was read and no source names its type designator; by its contents a 6275 (RM-154) package [D]: its directory lists BL200V0300.nep, BL200V0300.lba and the rest at the names and sizes of the files the second shelf's 6275 set holds unpacked beside its own 6276NB package (CDR_BL200V0300_6276NB_01), a TIKU flash file that accepts 1051 1052 2051 as the 6275's builds do, of the 6275's non-R-UIM line BL200, whose BL200V0400 build names RM-154; the BL200V0300 image's own identity block is not read. The DCT-3 collection holds the same package | census:dct4 out-of-scope packages; census:dct4-other the 6275 sets |
| `8280.zip` | 6 | `RH-10` | census:dct4 out-of-scope packages |
| `8280i.zip` | 3 | none — by its name a variant of the 8280 ('RH-10'); its own type designator is not stated | census:dct4 out-of-scope packages |
| `2112.zip` | 8 | `RH-57` | census:dct4 out-of-scope packages |
| `2115.zip` | 1 | none — by its name of the 2115i's line ('RH-66'); its own type designator is not stated | census:dct4 out-of-scope packages |
| `2116.zip` | 2 | `RH-66` | census:dct4 out-of-scope packages |
| `2125-2125i.zip` | 5 | `RH-71` | census:dct4 out-of-scope packages |
| `2126.zip` | 1 | `RH-71` | census:dct4 out-of-scope packages |
| `2255.zip` | 5 | `RM-97` | census:dct4 out-of-scope packages |
| `2270.zip` | 1 | `RH-3P` | census:dct4 out-of-scope packages |
| `2272.zip` | 2 | none — a model of the RH-3 line by its service archive's name (2270, 2272, 2275, 2285); the documents carry it only in a file name, and which type designator it bears is not stated | census:dct4 out-of-scope packages |
| `2275.zip` | 1 | `RH-3DNG` | census:dct4 out-of-scope packages |
| `2280.zip` | 3 | `RH-17` | census:dct4 out-of-scope packages |
| `2285.zip` | 2 | `RH-3` | census:dct4 out-of-scope packages |
| `2355.zip` | 2 | `RM-121` | census:dct4 out-of-scope packages |
| `2865.zip` | 1 | `RM-193` | census:dct4 out-of-scope packages |
| `Nokia_DCT3_firmwares (loose CDMA NFP archives)` | 74 | `RH-3`, `RH-3DNG`, `RH-3P`, `RH-10`, `RH-17`, `RH-27`, `RH-34`, `RH-44`, `RH-48`, `RH-55`, `RH-57`, `RH-61`, `RH-66`, `RH-71`, `RM-11`, `RM-19`, `RM-20`, `RM-60`, `RM-66`, `RM-97`, `RM-121`, `NHP-2AX`, `NPD-1`, `NPD-1AW`, `NPD-4AW`, `RM-41`, `RM-59`, `RM-61`, `RM-96`, `RM-193` | census:dct3 what did not open, the DCT-3 folder; reading:dct3 |
| `the second DCT-4 shelf (loose CDMA NFP archives)` | 6 | `RH-17`, `RH-34`, `RM-11`, `NHP-2AX` | census:dct4-other per product type |

### Family-level corrections

| Family | The record | The documents | Source |
|---|---|---|---|
| `tiku` | one marking for the family: 'TIKU ... F751728A ... CBUS device 6, ZOCUS' (prior:work the families) | four markings: F751876C (TIKU 1.22), F751876D (TIKU 1.23), F751728A (TIKUEDGE 1.1), F761932 (TIKUEDGE 2.0, the 2865's list); CBUS device 6 retired by survey:tiku-wd2 | reading:dct4 |
| `tiku` | the die's classes not told apart (prior:work TIKU) | four processor classes by what the documents print: TIKU 1.2x (WCDMA: 6650, 7600), TIKUEDGE 1.1 / v1.11 (C035, 288 balls), TIKUEDGE v2.0 (C027, 289 balls), and the stacked TikuEDGE 'TESP' with its memory package 'TEMS' on top (7280, 7380, 6111, the 8800 line); the core supply follows the class: LM2708 at 1.57/1.35 V on v1.1 / v1.11 and the unversioned stacked boards, LM3661 at 1.35/1.05 V on every board whose list names a v2 die [D] | reading:dct4 |
| `wd2` | 'Bluetooth modules (BT102, LRB-2/LRB-4, TJA4) whose firmware ships inside the MCU image' (prior:work the hardware families; corrected for the TJA4 by survey:tiku-wd2) | confirmed for the modules (flashed with the phone; a 'BT only' flash option); BT102 and LRB-2 are one part (code 4350289); LRB-4 = 'BT202' (0700079), LRB-5 = 'BT202E' (0700101), the N-Gage QD Americas' 'BT202i' 0700085 | reading:dct4 |
| `wd2` | the die as a property of the product (prior:manifest, one die per row) | the die is not a property of the product: the 6600 carries three dies over its life (v2.4, v3.2, v3.2E), the 3660 two generations; a board descriptor needs die alternatives keyed by hardware id, the image deciding which it accepts | reading:dct4 |
| `upp` | the families 'UPP v2.3/2.4 (TDMA/low)' and 'UPP4M' as two (prior:manifest) | one device: order code 4370811, marking F741809C, printed 'UPP v2.3' (2001), 'UPP V2.4' and 'UPP4M V2.4' (2003), and named 'UPPv4M, 4 Mbit' in every system chapter | reading:dct4 |
| `upp` | 'UPP8M v6.11' for every late UEMCLite phone (prior:manifest rows 78-105) | two dies: v6.4 (order code 4377228) on the 2220 slide, the 2320/2323/2330 classic, the 2720 fold (by its sheet) and the 7100 Supernova, with the Liteplus V2.2 companion (TFBGA148) on all but the 2220 slide; v6.11 (4377463, 4377461) on the 5000, 1680 classic, 2600 classic, 2630, 2660, 2760, 7070, the 2680 slide (with the Liteplus) and the late 6070 | reading:dct4 |
| `upp` | 'UPP Costo' as a UPP with the UEMCLite (prior:manifest rows 140-145) | a single-chip baseband and radio: a UPP2M_v2 core with the digital radio processor 'DRP2' inside and no RF IC on the board, paired with the mixed-signal ASIC LITTI (labelled UEMCLITE_V3.0 on some sheets); also the 1112 RH-94 / RH-95 | reading:dct4 |
| `upp` | the generation label 'DCT-4.5' reserved for TIKU (prior:work) | Nokia's manuals print 'DCT4.5' for UPP8M phones with a UEMEK or UEMCR (3220, 3220b, 6020, 6021, 6101, 6103, 2366i) and 'DCT4' for the two-node phones the matrix calls 'DCT4.5 + OMAP APE': the label is a field of the product, not a family | reading:dct4 |
| `mad` | no Nokia document uses the term 'DCT3.5' (prior:work the hardware families) | 'DCT3.5' is printed in four manuals: the 3210's and the 7110's (MAD2PR1), the 7190's and the Card Phone 2.0's (MAD2WD1); the label goes with the single board and the serial COBBA and CCONT links | reading:dct3 |
| `mad` | MAD2WD1: 'WD' read as a watchdog variant (prior:work the hardware families) | the Card Phone glossary: MAD2WD1 is the MCU, ASIC and DSP with HSCSD-specific changes; MAD2PR1 a modified MAD2 in 144 pins instead of 176 | reading:dct3 |
| `mad` | the DSP clock: 45.5 MHz (5510) against 78 MHz (RPM-1) as two documents disagreeing (prior:work the hardware families) | four printed figures that follow the ASIC and the board: 52 MHz (MAD2, MAD2PR1), 45.5 MHz (MAD2WD1, and the 9110's MAD2), 78 MHz (the Card Phone), 'TBD' (the 7110) | reading:dct3 |
| `mad` | two mask-ROM generations (ROM-4, ROM-6); the ROM's size unknown (prior:work the hardware families; the MAD family's sketch) | the library's phones carry rom2 (MAD1, MAD4), rom3, rom4 (v14, v25, v27), rom5 (MAD2WD1 v18) and rom6 (MAD2WD1 v16, MAD1 v18); the sizes are printed: 68 kW ROM and 12 kW RAM on MAD2 and MAD2PR1, 80 kW ROM and 16 kW RAM on MAD2WD1 and MAD4; MAD2WD1 is uBGA144, marking f741541h | reading:dct3 (items 5, 13) |
| `mad` | an external I2C 24Cxx EEPROM of 2 KB on ten early DCT-3 phones (prior:work the hardware families; the MAD family's sketch) | a serial EEPROM in four sizes: 2 kB (the 5110), 8 kB (5190, 6110, 6130, 6190, 9110, 6090), 16 kB (6150, 3210), 32 kB (8810); no '24Cxx' is printed; the TDMA and CDMA phones have one too; the MAD2WD1 phones, the 7110 and the Card Phone emulate it in the flash | reading:dct3 (items 6, 14) |
| `mad` | the display drivers PCD8544 (the 3310) and SED1565 (the 7110); the 8850's display 96 x 65 (prior:work the hardware families) | no Nokia document read names a driver IC (a chip-on-glass driver with display RAM, on the serial bus beside CCONT); the 8850's display is 84 x 48, module UX7 | reading:dct3 |
| `mad` | the memory map from the emulator and the RPE-1 manual; an 'HPI mailbox at 0x10000' (prior:work the hardware families) | the 9110 and 7110 manuals print the whole table: boot ROM at 0x0, API RAM at 0x00010000 (no document says 'HPI'), system logic 0x00020000, external RAM 0x00100000, ROM1 (the flash) 0x00200000, ROM2 0x00600000, EEPROM 0x00A00000 | reading:dct3 (items 9, 16) |
| `mad` | DCT-3 names PWB variants, not hardware ids (prior:work the MAD family's sketch) | several DCT-3 manuals print hardware ids: the 8210/8250 chart (HWID 1120 to 2103), the 3210's, the 5210's 05.02 / 06.00 / 08.01, the 8850's 0436 / 0440 / 0441 | reading:dct3 |
| `mad` | no DSP image in any DCT-3 package: the DSP's code is a mask ROM (census:dct3 DSP code) | every one of the 127 DCT-3 MCU images holds exactly one run of C54x code (19,968 to 58,368 bytes, 118 distinct): the code the MCU uploads to the DSP beside its mask ROM [D]; no package carries a separate DSP file | census:dct3 DSP code, against prior work and the readings |
| `mad` | two DCT-3 packages in the local archive, the 3610's and the 2100's (prior:work the hardware families) | the DCT-3 collection: 316 files, 196 DCT-3 firmware packages of 39 designators (reading:dct3), 127 DCT-3 MCU images of 32 product types (the census) | reading:dct3; census:dct3 MCU images |
| `rap` | the RAP to HELEN/OMAP link 'described nowhere' (prior:work the hardware families) | the schematics of every two-node phone read draw it: eight wires, flag, ready, data and wake each way -- the RAP's GENIO16-23 (bus MESSI_CMT) to the application processor's caflag ... acwake pins or its SSI1 block --, beside PURX to both nodes, SysClk 19.2 MHz from the RAP on the application processor's request, the 32 kHz sleep clock and APESleepX; one design from the 6630 (2004) to the N96 (2008); the protocol on the wires is named nowhere | reading:bb5 |
| `rap` | the RAP3G's core ARM926 and its DSP 'Lead3 PH3', from secondary sources (prior:work the hardware families) | no manual names the RAP3G's core or DSP; the RAPGSM manuals print ARM926 / ARM926EJ-S and 'Lead3 PH3', the E71's RAPIDO an ARM1136 with a 256 kB level-2 cache and a 'UMA 2.5 DSP megacell', the C5-03's design diagram an ARM1176 on RAPUYAMA; by the code, 114 product types are of the ARM926 class and 78 of the ARM11 class | reading:bb5; census:bb5 SoC |
| `rap` | the BB5 CBUS 'four-wire' and '4.39 MHz on HW53' from outside sources (prior:work the hardware families) | both printed: a four-wire half-duplex bus, the RAP its only master; 2.4 MHz on the RAPIDO v1.11/v1.12 engines and the E71, 4.39 MHz on HW51 and HW53 | reading:bb5 |
| `rap` | 'no BB5 phone is labelled Series 40' and 'late RM-xxx Series 40 phones are DCT-4, not BB5' (prior:work the hardware families) | the 8800 Arte's L1/L2 manual prints Series 40, the 2730c, 6303c and 6303i manuals name Series 40 editions; 90 BB5 product types carry no Symbian image (Series 40 by their software); the DCT-4 reading holds for 11 product types of the BB5 folder only | reading:bb5; census:bb5 image platform, OS and UI, against prior work and the readings |
| `rap` | prior work's BB5 device table: device 4, MMC, 'not in the corpus' (prior:work) | 914 files of the BB5 library address an MMC device: 908 user-area images on the cellular engine's MMC (12 product types) and the N95 8GB's four mass-memory images on the application engine's | census:bb5 arrangement, against prior work and the readings |
| `rap` | the table of contents at four places: 0x400, 0, 0x80000, 0xA0000, and the application engine's flash algorithm 'OMAP1610 GBBM-1.8.1 ALG' (survey:bb5-packages) | ten places: CMT 0x80000, 0x400, 0x40000, 0xA0000, 0x20000, 0x1500000, 0x140000 and APE 0, 0x200, 0xA0000; six algorithm values, adding OMAP1710 UNISTORE-II-1.2.1, OMAP2420 UNISTORE-II-1.2.1 and 1.5.1, and N8815 ALG STNFMS | census:bb5 flash layout, against prior work and the readings |
| `rap` | HELEN2 on the N91; HELEN2/HELEN3 as 'OMAP1610/1710' (prior:work the hardware families) | the N91 is HELEN3 by its schematics (HELEN2ES2.0 by its parts list) and OMAP1710 by its application engine's flash algorithm and hardware ids; the 6630's 'OMAP1610' is its Issue 1 wording, corrected to OMAP1710 in Issue 2; the OMAP1610-algorithm phones (6630, 6680, 6681, 6682, N70, N72, N90) accept application-engine ids spelled 1710 (and 1610 on the N70 and N72) | reading:bb5; census:bb5 SoC, surprises, against prior work and the readings |
| `rap` | 6680, 6681, 6682: the matrix lists no HELEN (prior:work the classification) | HELEN3 PS1.1E is D4800 on all three boards: the matrix carries it under other components | reading:bb5, Appendix C |
| `rap` | the hardware matrix's engines for the late Series 40 phones: the 5310, 3600 slide, 7310, 7610 'RAP3GS v23.1'; the 7510 'RAPIDO 2G'; the 6600 family 'RAP3G'; the 7390 'RAP3G'; the E5-00, 5630, 67xx 'RAPU'; the N8-00 'other' | the schematics: RAPS v3.01 / v3.03 (the 5310, 3600 slide, 7310, 7610, 7510), RAP3GS V3.02 (the 6600 family), RAP3GS v2.0 (the 7390), RAPUYAMA v1.11 (the E5-00, 5630, 67xx), RAPUYAMA with Gazoo (the N8-00, BB5) | reading:bb5 |
| `juno` | the Broadcom BCM21351 'Juno' phones as a platform outside BB5 (reading:bb5: 'other') | their packages are BB5 containers (the BB5 token, XSR 1.6, MuxOneNAND, the loaders ADA and RAP3NAND, a cellular software partition MCUSW) with no DSP partition, accepting an ASIC-id family of their own; their software's one hardware driver file names a BCM21331: the container's platform (BB5) and the board's chip (the documents' BCM21351) both stand | census:bb5 image platform, against prior work and the readings |
| `wd2` | the PT-6 as 'other', a camera with a GSM engine (reading:dct3) | UPP_WD2 cores (18 builds) with a Symbian 6.1 ROM: a WD2 product by its images; its dct4/ folder is new | census:dct3 the DCT-3 folder, surprises, against prior work and the readings |

### Product by product: the record against the documents (153)

| Products | About | The record | The documents | Source |
|---|---|---|---|---|
| [3210](dct3/3210-nse8/facts.yaml) `NSE-8`, [6210](dct3/6210-npe3/facts.yaml) `NPE-3`, [6250](dct3/6250-nhm3/facts.yaml) `NHM-3` | `sources.documents` | no parts list (prior:matrix) | parts lists exist (the 6210's MAD is on its schematic and in a bulletin) | reading:dct3 |
| [3210](dct3/3210-nse8/facts.yaml) `NSE-8`, [7110](dct3/7110-nse5/facts.yaml) `NSE-5`, [Card Phone 2.0](dct3/card-phone-2-0-rpm1/facts.yaml) `RPM-1` | `identity.label` | no Nokia document uses the term 'DCT3.5' (prior:work the hardware families) | 'DCT3.5' is printed in this product's manual (and the 7190's): the label goes with the single board and the serial COBBA and CCONT links | reading:dct3 |
| [3310](dct3/3310-nhm5/facts.yaml) `NHM-5` | `parts.display` | the PCD8544 display driver (prior:work the hardware families) | no Nokia document read names a driver IC: a chip-on-glass driver with an 84 x 48 bit display RAM, unnamed | reading:dct3 |
| [3350](dct3/3350-nhm9/facts.yaml) `NHM-9` | `identity.names` | the 3340 (the hardware matrix's row and the service archive's name) | the manual says 3350; "3340" is the archive's name only | reading:dct3 |
| [5110](dct3/5110-nse1/facts.yaml) `NSE-1`, [5130](dct3/5130-nsk1/facts.yaml) `NSK-1`, [5190](dct3/5190-nsb1/facts.yaml) `NSB-1` | `sources.documents` | no parts list in the archive (prior:matrix) | the parts lists are inside the system chapters (six for the 5110, six for the 5130, one for the 5190): the codes of MAD, CCONT, COBBA, the memories and the RF are read from them | reading:dct3 |
| [7110](dct3/7110-nse5/facts.yaml) `NSE-5` | `parts.display` | the SED1565 display driver (prior:work the hardware families) | no Nokia document read names a driver IC; the 7110's resolution is not printed anywhere in its archive | reading:dct3 |
| [8250](dct3/8250-nsm3d/facts.yaml) `NSM-3D` | `sources.documents` | the 8250 'not sourced' (prior:matrix) | the 8210 manual's Issue 4 covers NSM-3D with four RM7LD parts lists | reading:dct3 |
| [8850](dct3/8850-nsm2/facts.yaml) `NSM-2` | `parts.display` | a 96 x 65 display (prior:work the hardware families) | 84 x 48, module UX7, as the 8210's | reading:dct3 |
| [31](dct4/31-tme4/facts.yaml) `TME-4` | `identity.names` | '31, 6500', GSM (prior:manifest row 158) | a GSM 850/1900 terminal, the transceiver of the Nokia 32 | reading:dct4: DTX-3 gen p. 3, 5 |
| [32](dct4/32-dtx3/facts.yaml) `DTX-3` | `silicon.main_asic` | UPP / UEM (prior:manifest row 115) | the Nokia 32 is an application module (PWB JP-6 with its own MCU, codec, DTMF/FSK and trunk interface sheets) around a TME-3 or TME-4 transceiver; the UPP and the UEM belong to the transceiver | reading:dct4 |
| [610](dct4/610-tfe4/facts.yaml) `TFE-4` | `identity.names` | models '610, 610 810, 6310i'; not in the matrix (prior:manifest row 167) | the radio unit of the Nokia 610 (616 = RV-1, 810 = TFE-4R): UPP8M V1.1 + UEM V4.4 + Mjoelner, a 64 Mbit flash, a Bluetooth module; '6310i' occurs only inside the technical text, which is written from the 6310i baseband description | reading:dct4: L3/L4 p. 11-13, 24-25, 219 |
| [616](dct4/616-rv1/facts.yaml) `RV-1` | `silicon.main_asic` | UPP8M v1.1 with 'UEME; UEM' (prior:manifest row 11); UPP8M v2.6/2.10 LF + UEMK (the matrix, from the 616 spare-parts bulletin) | the L3/L4 parts list of the TF4 board: UPP8M v1.1 + UEM v4.4; the technical text: UPP8Mv1.4 with v2.x expected; the schematics label the parts UPP8M_V1.1_UBGA144 and UEM_V4.4_WDOGS_ENABLED on a sheet titled 'UEME, SIM' -- the only place a 'UEME' appears | reading:dct4: L3/L4 p. 24, p. 219; schematics |
| [1112](dct4/1112-rh94/facts.yaml) `RH-94` | `silicon.main_asic` | silicon unstated (prior:manifest row 147) | UPPCosto v1.3 (D7402, 4377438) + LITTI V2.3E (D2901, 4376573), flash 2M x16 (32 Mbit), no RF IC; EGSM 900/1800 by its SAW filters; sales name 1112 | reading:dct4: soldering table r. 2-17; schematics p. 2-3 |
| [1112](dct4/1112-rh95/facts.yaml) `RH-95` | `silicon.main_asic` | silicon unstated; an empty prior:matrix row (prior:manifest row 148) | the schematic image shows 'UPPCOSTO_V1.3', 'LITTI_V2_3E_WDENA', a NOR 2Mx16 and no RF IC: the Costo class | reading:dct4: schematics p. 1-3 |
| [1200](dct4/1200-rh99/facts.yaml) `RH-99` | `identity.names` | '1200 / 1200b / 1208 / 1208b' (prior:manifest row 143) | RH-99 is the B&W 1200 (EU); the colour 1208/1209 are RH-105 / RH-106; the PMIC the text calls 'LITTI' carries the label UEMCLITE_V3.0 on the schematic | reading:dct4: L3/L4 p. 17, 113-114; schematics p. 3 |
| [1200b](dct4/1200b-rh100/facts.yaml) `RH-100`, [1650b](dct4/1650b-rm306/facts.yaml) `RM-306` | `identity.names` | every sales name of the family against each designator (prior:manifest rows 140, 145) | RH-99 = EU mono, RH-100 = US mono, RH-105 / RH-106 = colour (1208); likewise RM-305 = EU, RM-306 = US | reading:dct4 |
| [1200b](dct4/1200b-rh100/facts.yaml) `RH-100`, [1650b](dct4/1650b-rm306/facts.yaml) `RM-306` | `silicon.main_asic` | 'UPP Costo' / UEMCLite (prior:manifest rows 140, 145) | a different class: per the manual a UPP2M_v2 plus an integrated Digital Radio Processor (DRP2); schematic label UPPCOSTO_V1.3A_PROD_UMC12A; the mixed-signal ASIC is called LITTI in the text and labelled UEMCLITE_V3.0_WD_ENA on the schematic; the matrix's 'rf_asic n/a' is correct: there is none | reading:dct4 |
| [1208](dct4/1208-rh105/facts.yaml) `RH-105` | `identity.radio` | the matrix note gives its band split as GSM 850/1900; prior:work's companion 'UEMCLite' | RH-99 and RH-105 are the EU versions (GSM 900/1800), RH-100 and RH-106 the US ones; RH-105/106 are the colour-display types (1208; 1209 in its own manual); the system chapter calls the companion LITTI ('UEMCLite/Litti' in troubleshooting) | reading:dct4 |
| [1208b](dct4/1208b-rh106/facts.yaml) `RH-106` | `silicon.pmic` | UPP Costo / UEMCLite (prior:manifest row 142) | UPPCosto V1.3a (4377008); D2901 is listed 'UEMCLITE V3.0 WD ENA' (4376521) in the RH-105 BOM and called LITTI in the manual text; the 1208's display is a colour CSTN (98x70 part), the 1200's an FSTN 96x68 | reading:dct4: RH-105 spare-part sheet r. 113-116, r. 76-77 |
| [1220](dct4/1220-nkc1/facts.yaml) `NKC-1` | `silicon.main_asic` | UPP v2.3 (prior:manifest row 108, as NKC-1X) | parts list 'UPP V2.3 F741809C'; system chapter 'UPPv4M, RAM size 4M' -- the same device under two names | reading:dct4: parts p. 6; sys p. 13 |
| [1220](dct4/1220-nkc1/facts.yaml) `NKC-1`, [2220](dct4/2220-rh42/facts.yaml) `RH-42`, [3320](dct4/3320-npc1/facts.yaml) `NPC-1` | `silicon.main_asic` | family 'UPP v2.3/2.4 (TDMA/low)' (prior:manifest) | the part printed 'UPP V2.3 / V2.4 F741809C', code 4370811, is named UPPv4M (RAM size 4M) in all three system-module chapters: prior work's family is the UPP4M family | reading:dct4 |
| [1600b](dct4/1600b-rh65/facts.yaml) `RH-65` | `silicon.main_asic` | not in the matrix (prior:manifest row 152) | UPP2M V2 + UEMCLite V2.2 + Hugin+ (the shared schematics and soldering-profile names; the RH-64 parts list) | reading:dct4 |
| [1650](dct4/1650-rm305/facts.yaml) `RM-305` | `silicon.pmic` | companion 'UEMCLite' (prior:manifest row 144) | the manual names the mixed-signal ASIC LITTI (BB4.1); the schematic label is UEMCLITE_V3.0_WD_ENA | reading:dct4: L3/L4 p. 117-118; schematics p. 12 |
| [1680 classic](dct4/1680-classic-rm394/facts.yaml) `RM-394` | `silicon.main_asic` | UPP4M (prior:manifest row 116; the matrix) | UPP8M v6.11: the schematic's D2800 is labelled UPP8M_V6.11_PROD, the system chapter says UPP8Mv6.11 and 256 Mbit + 32 Mbit; 'UPP4M' occurs in one troubleshooting sentence that the 2600 classic and 2760 manuals carry word for word | reading:dct4: 1680 classic L3/L4 Issue 2 p. 56, 150; schematics p. 1 |
| [1680 classic](dct4/1680-classic-rm395/facts.yaml) `RM-395` | `silicon.main_asic` | UPP4M (prior:manifest row 117) | UPP8M v6.11 (D2800, 4377463), UEMCLite V3.0, combo 256M NOR + 32M PSRAM; the only 'UPP4M' is one troubleshooting sentence that the 2630 manual carries identically | reading:dct4: RM-394 spare-part sheet r. 12-14; L3/L4 Issue 2 p. 150, p. 56 |
| [1680 classic](dct4/1680-classic-rm490/facts.yaml) `RM-490` | `silicon.main_asic` | blank (prior:manifest row 155) | by the sibling documents: UPP8M v6.11, UEMCLite V3.0, a 256/32 Mbit combo | reading:dct4 |
| [1681 classic](dct4/1681-classic-rh118/facts.yaml) `RH-118` | `silicon.main_asic` | UPP4M (prior:manifest row 118) | 'UPP4M' occurs in one troubleshooting sentence; the system chapter says UPP8M / UPP8Mv6.11 and 256 + 32 Mbit for all three types, and the RM-394 sheet lists 'UPP8Mv6.11 ... new security mode' (4377463) | reading:dct4: L3/L4 p. 56, 150; RM-394 spare-part sheet row 13 |
| [2125](dct4/2125-rh71/facts.yaml) `RH-71`, [6015](dct4/6015-rh55/facts.yaml) `RH-55` | `identity.names` | one sales model each (prior:manifest rows 65, 70) | one type covers five (RH-71) and four (RH-55) sales models with GPS and no-GPS builds; RH-55 also spans three memory fits (discrete 64/4, combo 64/16, combo 128/16) and two UPP revisions (V4.1E on the 6015, V4.2E on the 'i' models) | reading:dct4 |
| [2220](dct4/2220-rh40/facts.yaml) `RH-40`, [2260](dct4/2260-rh41/facts.yaml) `RH-41`, [3360](dct4/3360-npw1/facts.yaml) `NPW-1` | `silicon.main_asic` | 'UPP v2.4' (RH-41), 'UPP4M v2.4' (RH-40), 'UPP v2.3' (NPW-1) (prior:manifest rows 109, 119, 111) | one code 4370811, one marking F741809C, three names (v2.3 in 2001, UPP4M V2.4 and UPP V2.4 in 2003); all three system chapters say 'UPPv4M, 4 Mbit' | reading:dct4: the parts lists |
| [2220 slide](dct4/2220-slide-rm590/facts.yaml) `RM-590` | `silicon.main_asic` | UPP8M v6.11; RF 'Mjoelner'; memory and display unresolved in the matrix (prior:manifest row 78) | UPP8M v6.4 in the general chapter, in the system chapter of both issues and in the spare-part sheet (4377228); v6.11 does not occur in this product's documents; the RF IC is 'HUGIN+ PMB3258V1.1' (4380103); the sheet settles the memory as 256M NOR + 32M PSRAM (43470L8) and the LCD as 128x160 -- the 128/16 Mbit and 240x320 figures are a paragraph shared with other manuals | reading:dct4: L3/L4 p. 17, 141-142; spare-part sheet rows 13-14, 24 |
| [2220 slide](dct4/2220-slide-rm591/facts.yaml) `RM-591` | `silicon.main_asic` | UPP8M v6.11; UEMCLite (prior:manifest row 79) | UPP8M v6.4 (4377228) in the spare-part bulletin and both chapters of Issue 2; UEMCLITE V3.0 (4376521) confirmed | reading:dct4: RM-590 spare-part bulletin; L3/L4 Issue 2 p. 17, 142 |
| [2300](dct4/2300-rm4/facts.yaml) `RM-4` | `silicon.main_asic` | UPP2M v1.0 (prior:manifest row 137) | plus UPP2M v2 on later hardware, MCU SW 6.64 or later mandatory | reading:dct4: bulletin 'New UPP version supported in MCU SW 6.64' |
| [2300](dct4/2300-rm5/facts.yaml) `RM-5` | `silicon.main_asic` | UPP2M v1.0 (prior:manifest row 138) | plus a later hardware with UPP2M v2, flashed only with MCU SW 6.64 or later (the bulletin is issued for RM-4) | reading:dct4: RM-4 SB-028 |
| [2320 classic](dct4/2320-classic-rm514/facts.yaml) `RM-514` | `silicon.main_asic` | UPP8M v6.11 / UEMCLite; model '2330 / 2320 / 2323 classic' (prior:manifest row 82) | UPP8M v6.4 (4377228) + Liteplus V2.2 (TFBGA148, 4376041), combo 256M + 32M -- in the BOMs of RM-512 and RM-543 and in the manual text of both issues; 2330 classic = RM-512/513, 2323 classic = RM-543, so RM-514 = 2320 classic [D] | reading:dct4: RM-512 / RM-543 spare-part sheets r. 11-14; L3/L4 Issue 2 p. 154, Issue 1 p. 152 |
| [2320 classic](dct4/2320-classic-rm515/facts.yaml) `RM-515` | `silicon.main_asic` | '2330 classic / 2320 classic / 2323 classic', UPP8M v6.11, UEMCLite (prior:manifest row 83) | the US version of RM-514 (2320 classic): no camera, no FM radio, no Bluetooth; system chapter and sibling sheets: UPP8M v6.4; the PMIC is 'Liteplus' (LITEPLUS V2.2, TFBGA148, 4376041), not UEMCLite (TFBGA120) | reading:dct4: L1/L2 p. 1; L3/L4 p. 17-18, 154; RM-512 sheet rows 12-13 |
| [2323 classic](dct4/2323-classic-rm543/facts.yaml) `RM-543` | `silicon.main_asic` | model '2330c / 2320c / 2323c'; UPP8M v6.11; UEMCLite (prior:manifest row 84) | the 2323 classic alone (RM-512/513 = 2330 classic, RM-514/515 = 2320 classic); UPP8M v6.4 (4377228); LITEPLUS V2.2 TFBGA148 (4376041) | reading:dct4: L1/L2 2.0 p. 1; RM-543 spare-part bulletin |
| [2330 classic](dct4/2330-classic-rm512/facts.yaml) `RM-512` | `identity.names` | '2330 classic / 2320 classic / 2323 classic' (prior:manifest row 80) | one manual for RM-512/513/514/515/543; the archive's bulletins name RM-512 '2330 Classic' and RM-543 '2323 Classic'; Bluetooth + FM only on RM-512/513/543, a camera only on RM-512/513 | reading:dct4 |
| [2330 classic](dct4/2330-classic-rm512/facts.yaml) `RM-512` | `silicon.main_asic` | UPP8M v6.11; UEMCLite (prior:manifest row 80; the matrix) | the manual text and the schematic label read v6.4 (UPP8M_V6.4_PROD); the companion is Liteplus V2.2, not UEMCLite | reading:dct4: L3/L4 p. 154; schematics |
| [2330 classic](dct4/2330-classic-rm513/facts.yaml) `RM-513` | `silicon.main_asic` | UPP8M v6.11; companion UEMCLite (prior:manifest row 81; the matrix) | UPP8M v6.4: schematic D2800 UPP8M_V6.4_PROD, 'UPP8Mv6.4' in both issues of the manual; PMIC label LITEPLUS_V2.2_WDENA; memory PF38F4040L0YWA, 16Mx16 NOR + 2Mx16 PSRAM (the matrix quoted the manual as saying v6.11; it does not) | reading:dct4: schematics p. 8; L3/L4 p. 154 (Issue 2), p. 152 (Issue 1) |
| [2355](dct4/2355-rm121/facts.yaml) `RM-121` | `identity.radio` | network GSM; UPP / UEMC (prior:manifest row 112) | a CDMA phone: RF chain Jedi / Yoda / Alfred, power amplifier Orca (AMPS / cell), an R-UIM connector; UEMC D2200, UPP D2800, flash D3000 | reading:dct4: 'doc:rm121' schematics p. 7-19; soldering-profile names |
| [2366i](dct4/2366i-rm155/facts.yaml) `RM-155`, [3220](dct4/3220-rh37/facts.yaml) `RH-37`, [3220b](dct4/3220b-rh49/facts.yaml) `RH-49`, [6020](dct4/6020-rm30/facts.yaml) `RM-30`, [6021](dct4/6021-rm94/facts.yaml) `RM-94`, [6101b](dct4/6101b-rm77/facts.yaml) `RM-77`, [6103](dct4/6103-rm161/facts.yaml) `RM-161` | `identity.label` | DCT-4 (prior:work keeps 'DCT-4.5' for TIKU; prior:matrix labels it 'DCT4') | the manual calls its own engine 'DCT4.5' (the UEMEK or UEMCR attributed to DCT4.5, the UPP to DCT4): Nokia's use of the label is wider than prior work's | reading:dct4 |
| [2600](dct4/2600-rh59/facts.yaml) `RH-59` | `silicon.main_asic` | 'UPP (rev unstated)', UEM (prior:manifest row 113) | the schematic symbol at D400 is labelled 'UPP8M_V2.6_2.10', the sheet title says 'UEMK'; the text: 2 Mbit internal SRAM, 32 Mbit flash; the LCD list item is 130x130 4k CSTN against '128x128' in the feature list | reading:dct4: sysmo p. 23; schematics p. 2, 5-6; spare-parts list |
| [2600 classic](dct4/2600-classic-rm341/facts.yaml) `RM-341`, [2760](dct4/2760-rm259/facts.yaml) `RM-259` | `memory.nand_combo` | 128 Mbit + 16 Mbit (the prior:matrix row of RM-341; the manuals' prose) | the schematics label D3000 K5N5633ATM 'COMBO 256M NOR + 32M PSRAM' on both; the matrix records this for RM-259 only | reading:dct4 |
| [2600b](dct4/2600b-rh60/facts.yaml) `RH-60` | `silicon.main_asic` | 'UPP (rev unstated)', 'UEM' (prior:manifest row 114) | schematic labels UPP8M_V2.6_2.10 and UEMK, board 1hh_06 | reading:dct4: L3/L4 08-schematics p. 2, 6 |
| [2630](dct4/2630-rm298/facts.yaml) `RM-298`, [5000](dct4/5000-rm362/facts.yaml) `RM-362` | `memory.nand_combo` | 128 Mbit NOR + 16 Mbit PsRAM (prior:matrix) | BOM and schematics: 256M NOR + 32M PSRAM; the '128 + 16' is stale shared manual text | reading:dct4: spare-part sheets (r. 175; r. 14); schematics p. 2 |
| [2630](dct4/2630-rm299/facts.yaml) `RM-299` | `memory.nand_combo` | 128 + 16 Mbit (prior:matrix) | spare-part sheet: COMBO 256M NOR + 32M PSRAM; system chapter text: 128 + 16 Mbit | reading:dct4: spare-part sheet row 175; L3/L4 p. 143 |
| [2680 slide](dct4/2680-slide-rm393/facts.yaml) `RM-393` | `silicon.pmic` | companion UEMCLite (prior:manifest row 92) | 'Liteplus' (schematics symbol LITEPLUS_V2.2_WDENA); the display is 128x160 and the camera VGA by the spare parts, against the feature page's 320x240 and 1.3 MP | reading:dct4: schematics p. 3; level-2 sheet r. 14, r. 38-39 |
| [2720 fold](dct4/2720-fold-rm519/facts.yaml) `RM-519` | `silicon.main_asic` | UPP8M v6.11; 'UEMCLite; UEM' (prior:manifest row 93) | system chapter v6.11, spare-part sheet v6.4 (4377228); PMIC LITEPLUS V2.2; board 2VV by the schematics | reading:dct4: L3/L4 p. 152; spare-part sheet rows 12-13 |
| [2720 fold](dct4/2720-fold-rm520/facts.yaml) `RM-520` | `silicon.main_asic` | UPP8M v6.11; 'UEMCLite; UEM' (prior:manifest row 94) | spare parts: UPP8M v6.4 + LITEPLUS V2.2; the manual text says v6.11 | reading:dct4: RM-519 spare-part bulletin; L3/L4 p. 152 |
| [2760h](dct4/2760h-rm391/facts.yaml) `RM-391` | `identity.names` | model '2760' (prior:manifest row 157) | Nokia 2760h, added to the 2760 L1/L2 manual on 17.04.2008 | reading:dct4: L1/L2 4.0 p. 1, p. 3 |
| [3100](dct4/3100-rh19/facts.yaml) `RH-19` | `silicon.main_asic` | UPP8M v2.2, UEMK (prior:manifest row 18) | the parts list prints V2.2 F751986B under code 4370931 (a code the NPL-2 bulletin assigns to V2.6 F751986E); the baseband chapter says 'UPP8Mv2.6 (RH-19)'; later UPP8M V4.x 4377013 with UEMC 4376401 and MCU SW 6.11+ | reading:dct4: Issue 3 parts p. 17; bb p. 6; bulletins |
| [3200](dct4/3200-rh30/facts.yaml) `RH-30` | `silicon.main_asic` | UPP8M v3.5 / UEMK_EDGE (prior:manifest row 47) | plus, from HWID 1606: UPP8M V4.2E F761806 (4377013) + UEMC 4.4 (4376401), MCU SW 5.29 / 5.31 required | reading:dct4: bulletin 'New HWID version 1606' p. 1 |
| [3360](dct4/3360-npw1/facts.yaml) `NPW-1` | `silicon.main_asic` | family 'UPP v2.3/2.4 (TDMA/low)' (prior:manifest row 111) | the system chapter calls the part 'UPPv4M' with 4M RAM and a 32 Mbit flash; the parts list prints only 'uPP v2.3 f741809c' -- the UPP4M under its part name (the same wording in the 1220 manual) | reading:dct4: 03Sys p. 14-15 |
| [3360](dct4/3360-npw1pa/facts.yaml) `NPW-1PA` | `silicon.main_asic` | no silicon (prior:manifest row 159) | NPW-1's: UPP 'v2.3' F741809C (4370811) + UEM v4.4 (4370805) + Safari_T2 + a 32 Mbit flash; neither 'NPW-1PA' nor '3361' occurs in any text of the 3360 archive | reading:dct4: 04Parts p. 7 |
| [3510](dct4/3510-nhm8/facts.yaml) `NHM-8` | `identity.names` | two rows: 'NHM-8NX' in the matrix (row 1, no package) and 'NHM-8, not in the matrix' (row 160, 4 packages) | one phone: the L3/L4 manual is titled NHM-8NX, the L2 manual 'Nokia 3510 NHM-8'; nothing in the documents explains the library's '6500' / '8310' package names under NHM-8 | reading:dct4 |
| [3570](dct4/3570-npd1/facts.yaml) `NPD-1` | `silicon.pmic` | companion UEM (prior:manifest row 22) | UEMK (4370825) | reading:dct4: parts p. 18 |
| [3585](dct4/3585-npd1aw/facts.yaml) `NPD-1AW` | `silicon.main_asic` | no silicon (prior:manifest row 171: 'UPP (CDMA, rev unknown)') | UPP8M v2.2 (F751986B C035, 4370873), UEMK (4370825), flash 4Mx16 (4341381), Batman-D / Robin-D / Alfred radio | reading:dct4: 3-npd1parts p. 18, 30 |
| [3585i](dct4/3585i-npd4aw/facts.yaml) `NPD-4AW` | `silicon.main_asic` | UPP, revision unknown (prior:manifest row 172) | UPP8M V2.2 F751986B (4370873) + UEMK (4370825) + the GPS ASIC TWL5001 | reading:dct4: parts p. 20 |
| [5000](dct4/5000-rm362/facts.yaml) `RM-362` | `parts.display` | the matrix flags 320x240 against 128x160 | BOM: LCD 240x320, 262k colours, plus a display ASIC 'HAZE CUSTOM ASIC V1' (D2801) | reading:dct4: spare-part sheet r. 13; 'Mechanical SPL' r. 16-17 |
| [5000](dct4/5000-rm363/facts.yaml) `RM-363` | `parts.display` | display and memory from the shared paragraph (prior:matrix) | a 240x320 262k TFT driven through a 'Haze' custom ASIC (D2801, 4377128); combo 256M + 32M (4347980); UPP8M v6.11 code 4377463 | reading:dct4: L3/L4 p. 17, 158; spare-part sheet rows 12-14 |
| [5100](dct4/5100-npm6x/facts.yaml) `NPM-6X`, [6510](dct4/6510-npm9/facts.yaml) `NPM-9` | `silicon.main_asic` | UPP8M v1.1 (NPM-9) / v2.2 (NPM-6X) (prior:manifest rows 7, 27) | later interchangeable UPP8M V2.2 and V2.6/2.10 (4370873, 4370931); the NPM-9 also UEM V6.0, then UEMK | reading:dct4: bulletins SB-029/-030/-031 (NPM-9), SB-018 (NPM-6) |
| [6030b](dct4/6030b-rm225/facts.yaml) `RM-225` | `silicon.main_asic` | not in the matrix (prior:manifest row 162) | UPP4M V3 + UEMCLite V3.0 + combo 128M NOR + 16M PSRAM + TEA5761UK, board 1mf_58 | reading:dct4: RM-225 schematics p. 1-4 |
| [6060](dct4/6060-rh97/facts.yaml) `RH-97` | `silicon.main_asic` | 'UPP-class (not in the matrix)' (prior:manifest row 163) | a 900/1800 member of the 6060 family (siblings: UPP4M V3 + UEMCLite V2.2); nothing component-level | reading:dct4: L1/L2 p. 1-2 |
| [6061](dct4/6061-rh98/facts.yaml) `RH-98` | `silicon.main_asic` | '6060, 6060v, 6061', no silicon (prior:manifest row 164) | RH-98 = 6061 (850/1900) beside RH-74; platform UPP4M v3 + UEMCLite v2.2 + PMB3258 (from RH-73/74) | reading:dct4: L1/L2 5.0 p. 1-2; L3/L4 p. 230 |
| [6070](dct4/6070-rm166/facts.yaml) `RM-166` | `silicon.main_asic` | ASIC column 'UPP8M v6.11; UEMEK v3.0' (prior:manifest row 99) | two generations in one type: UPP8M v4.2/4.3/4.31 (4377011) + UEMEK v2.0/v3.0, then UPP8M v6.11 (4377461) + UEMEK v3.0 only | reading:dct4: SB-014; spare-part spreadsheet |
| [6070b](dct4/6070b-rm167/facts.yaml) `RM-167` | `silicon.main_asic` | blank (prior:manifest row 165) | UPP8M V4.2/4.3/4.31 (4377011) with UEMEK2v0 or UEMEK3v0, later UPP8M v6.11 (4377461) with UEMEK3v0 (4376557) only; HELGO85G/86G; combo 128M NOR + 16M PSRAM (4347711) | reading:dct4 |
| [6101b](dct4/6101b-rm77/facts.yaml) `RM-77` | `silicon.main_asic` | 'UPP-class (not in the matrix)' (prior:manifest row 168) | the hardware of RM-76 (UPP8M V4.2E / 'v4.3', UEMEK v2.0, Helgo86G) with a different antenna stub and five RF matching parts; one MCU SW for both | reading:dct4: L3/L4 p. 39, 292, 361-362 |
| [6102i](dct4/6102i-rm162/facts.yaml) `RM-162` | `silicon.main_asic` | '6102i 6103b', no silicon (prior:manifest row 169) | UPP8M V4.2E + UEMEK V2.0 + HELGO86G + BC4-ROM, board 1ufa_10a | reading:dct4: schematics 1.0 p. 1, 4-6, 9 |
| [6225](dct4/6225-rh27/facts.yaml) `RH-27` | `silicon.companions` | consistent with prior work | later parts in Nokia's soldering table: GPS ASIC TWL5001 V2.0 (4371001), combo 128M NOR + 16M UTRAM (4347029) | reading:dct4: soldering table |
| [6340i](dct4/6340i-rh13/facts.yaml) `RH-13` | `identity.radio` | network 'TDMA' (prior:manifest row 5) | the 6340i is a GAIT phone: AMPS + TDMA 800/1900 + GSM 1900 | reading:dct4 |
| [6385](dct4/6385-nhp2ax/facts.yaml) `NHP-2AX` | `identity.names` | models '6370 / 6385' (prior:manifest row 30) | NHP-2AX = 6385 (tri-mode, module 0201685); the 6370 is NHP-2FX (PCS only, module 0202037) | reading:dct4: parts p. 3, sys p. 11 |
| [6620](dct4/6620-nhl12/facts.yaml) `NHL-12` | `memory.nand_combo` | the application memory: '256 Mbit NOR' (the matrix note), 'DoC 128 MB-1 GB' (prior:work the classification), 'DOC or raw NAND [U]' (prior:work the classification) | a 256 Mbit NAND (K9F5608Q0C) behind the 'Seija' flash-interface adapter ASIC (S3CI9E0X01; the parts list's 'ADAPTER FBGA64') on EMIFS CS0; loader OMAP1510_SAMSUNGSEIJA_4.adl; and the display on EMIFS CS1 | reading:dct4: doc:nhl12/Iss3/06-nhl12-baseband p. 15-16, 35; 08-nhl12-schem p. 29; 03-nhl12-servsw p. 84 |
| [6620](dct4/6620-nhl12/facts.yaml) `NHL-12`, [7710](dct4/7710-rm12/facts.yaml) `RM-12` | `silicon.clocks` | OMAP clock 168 MHz (7710), 123 or 150 MHz (6620), from specification sites (prior:work the Symbian models from public sources) | Nokia's chapters: 150 MHz ARM and 150 MHz DSP on both | reading:dct4: doc:rm12/Iss1/01-rm-12-gen p. 4; doc:nhl12/Iss3/06-nhl12-baseband p. 12 |
| [6820](dct4/6820-rh26/facts.yaml) `RH-26` | `identity.radio` | the matrix note calls it 'not an Americas 850 variant' (from the PA row, 900/1800/1900) | the general chapter gives GSM 850/1800/1900 throughout | reading:dct4: 01-rh26-gen p. 5, 7, 8 |
| [7070 Prism](dct4/7070-prism-rh116/facts.yaml) `RH-116` | `silicon.main_asic` | UPP8M, revision unstated (prior:manifest row 102) | the baseband text names UPP8Mv6.11 (a shared chapter; no BOM in the archive) | reading:dct4: L3/L4 Issue 2 p. 126 |
| [7070 Prism](dct4/7070-prism-rh117/facts.yaml) `RH-117` | `silicon.main_asic` | UPP8M, revision unstated (prior:manifest row 103) | the system paragraph it shares with the 2630 family reads 'UPP8Mv6.11'; nothing product-specific confirms it | reading:dct4: L3/L4 p. 126 |
| [7100 Supernova](dct4/7100-supernova-rm438/facts.yaml) `RM-438` | `silicon.main_asic` | UPP8M (rev unstated); 'UEMCLite; UEM'; the matrix's '2 MP camera' (prior:manifest row 104) | 'UPP8Mv6.4' in the text; Liteplus; a 1.3 Mpix camera (1280x1024) | reading:dct4: L3/L4 Issue 2 p. 17, 137, 158 |
| [7100 Supernova](dct4/7100-supernova-rm439/facts.yaml) `RM-439` | `silicon.main_asic` | UPP8M (rev unstated); 'UEMCLite; UEM' (prior:manifest row 105) | v6.4, Liteplus V2.2 | reading:dct4 |
| [7200](dct4/7200-rh23/facts.yaml) `RH-23` | `silicon.main_asic` | UPP8M v2.2 / UEMK v4.4 (prior:manifest row 37) | two sets: that one (parts list, 2004 schematics) and UPP8M V3.5 F751542I (4375019) + UEMK_EDGE (4370959) (bulletin SB-025 of 2005; the block diagram's 'UPP8mv3' / 'UEMKEdge'); which hardware id carries which is not stated | reading:dct4: parts list p. 12; SB-025 |
| [7250](dct4/7250-nhl4j/facts.yaml) `NHL-4J` | `silicon.main_asic` | UPP8M v2.2 (prior:manifest row 39) | also V2.6 (4370931) from SB-011 (2003-07) | reading:dct4: bulletin 'UPP (D400) changed' |
| [7710](dct4/7710-rm12/facts.yaml) `RM-12`, [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4`, [9300i](dct4/9300i-ra8/facts.yaml) `RA-8` | `identity.label` | generation 'DCT4.5 + OMAP APE' (prior:matrix) | the documents print 'DCT4 common baseband'; 'DCT4.x' appears only in abbreviation lists; 'DCT4.5' nowhere | reading:dct4: doc:rm12/Schematics_4.0 p. 2; doc:rae6/Iss1/06-rae6-BB p. 12; doc:ra2/Iss1/06-ra2-BB p. 5, 10 |
| [8910](dct4/8910-nhm4/facts.yaml) `NHM-4` | `identity.names` | 'NHM-4N', an 8910 netmonitor set, as a product type (prior:manifest row 170) | the documents know NHM-4 (8910) and NHM-4NX / 'NHM-4i' (8910i); the repair hints say both the 8910 and the 8910i carry NHM-4NX on the label; one swap list writes 'NHM-4NS'; 'NHM-4N' is never a type of its own | reading:dct4 |
| [8910i](dct4/8910i-nhm4nx/facts.yaml) `NHM-4NX` | `silicon.main_asic` | UPP8M, revision unstated; UEM v4.4; UEMK; the matrix doubts the name (prior:manifest row 107) | the 8910i parts list (LA4_21 module 0201978): UPP8M V2.2 F751986B (4370873) + UEMK (4370825); the chapter is headed 'NHM-4NX ... Nokia 8910i' and Nokia's software list has '8910i / NHM-4NX'; the bulletins say 'NHM-4i' for the same phone | reading:dct4: Issue 3 '12-nhm4i-feats' p. 1-14 |
| [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4`, [9300i](dct4/9300i-ra8/facts.yaml) `RA-8` | `silicon.main_asic` | the cellular engine 'STUF; UPP' with the UPP unidentified; its flash '32 Mbit' (prior:work the hardware families) | 'StUF = Stacked UPP + Flash'; the 9300i's diagram names UPP8M v4.2 + 64 Mbit; the text's 32 Mbit sentence is the 9500's, carried over; no code or marking is printed anywhere | reading:dct4: doc:rae6/Iss1/06-rae6-BB p. 10, 12-13; doc:ra8/Iss1/06-ra8-BB p. 10 |
| [9300b](dct4/9300b-ra4/facts.yaml) `RA-4` | `sources.documents` | 'derived; the manual is RAE-6 only' (the matrix, confidence D) | the L3/L4 manual is titled RAE-6/RA-4 throughout and has a page of RA-4 variant parts (two SAW filters; GSM 850 in place of 900): the row is [C:fw] | reading:dct4: doc:rae6/Iss1/01-rae6-general p. 5, 9; 02-rae6-parts p. 27 |
| [9500](dct4/9500-ra2/facts.yaml) `RA-2`, [9500b](dct4/9500b-ra3/facts.yaml) `RA-3` | `parts.keypad` | keyboard controller 'COP8TAC9HYQ' (prior:work the classification, from a web schematic) | a flash-programmed COP8TAC9, replaced by a mask-ROM COP8TAC5 from a stated serial range | reading:dct4: doc:ra2/SB PDA keyboard controller p. 1-2 |
| [3650](dct4/3650-nhl8/facts.yaml) `NHL-8` | `silicon.main_asic` | 'UPP_WD2 v2.2' (prior:manifest row 175); '3650, 7650, N-Gage: v2.x' (survey:tiku-wd2) | the 3660 also carries v3.2 (4377001) -- and the 3650's software does not support it | reading:dct4: doc:nhl8/SB/Component_changes_version_5 p. 1-2 |
| [3650](dct4/3650-nhl8/facts.yaml) `NHL-8`, [6600](dct4/6600-nhl10/facts.yaml) `NHL-10` | `silicon.clocks` | the core-voltage strap 'contradicted between NHL-10 SB-046 and NHL-8 SB-027' (prior:work the hardware families) | NHL-10: R263 = 1.8 V for v2.x, R264 = 1.5 V for v3.x; NHL-8 SB-027 prints the reverse, but the NHL-8 schematics annotate 1.8 V with R263 fitted, and the v3.2E boards run VCOREA at 1.5 V -- the SB-027 table is the odd one [D]: v2.x 1.8 V, v3.x 1.5 V | reading:dct4: doc:nhl10/SB/nhl10-037 p. 1; doc:nhl8/Schematics_3.0 p. 5; doc:rh51/Schematics 5.0 sheet A-5 |
| [6260](dct4/6260-rm25/facts.yaml) `RM-25` | `silicon.main_asic` | main ASIC 'UPP_WD2', no version, no marking (the matrix; prior:manifest row 176) | D370 = UPP_WD2 v3.2E, F751748B, UBGA240, code 4377007 | reading:dct4: doc:rm25/SB/Special_component_handling_for_RM-25 p. 2; doc:rm25/Iss2 p. 279-280 |
| [6600](dct4/6600-nhl10/facts.yaml) `NHL-10` | `silicon.main_asic` | 'v2.4 / v3.2 (by HWID)' (prior:manifest row 177) | also v3.2E (4377007) on RoHS hardware from HWID 8405, with PMB3347, LRB-5 and other flash and SDRAM codes; twelve HWID values between 8101 and 8414 | reading:dct4: doc:nhl10/SB/RoHS_compliant_components... v2 p. 1-2; nhl10-031, nhl10-037 |
| [6670](dct4/6670-rh67/facts.yaml) `RH-67`, [6670b](dct4/6670b-rh68/facts.yaml) `RH-68`, [7610](dct4/7610-rh51/facts.yaml) `RH-51`, [7610b](dct4/7610b-rh52/facts.yaml) `RH-52` | `identity.radio` | 'GSM/EDGE' (prior:work the classification, from the PA's name) | GPRS multislot class 6, no EDGE (the 7610, 6670 and 6260; the 3230 has EGPRS class 5, downlink only) | reading:dct4: doc:rh51/Iss3/01-rh51-gen p. 6 |
| [7650](dct4/7650-nhl2na/facts.yaml) `NHL-2NA` | `parts.sensors` | 'ambient light sensor SFH3410/BPW34 (V130/V335)' (prior:matrix) | V335 is the proximity detector's photodiode; only V130 is the light sensor | reading:dct4: doc:nhl2/Iss2A1/3-nhl2-sys p. 28-30 |
| [7650](dct4/7650-nhl2na/facts.yaml) `NHL-2NA` | `identity.names` | two product types, NHL-2 and NHL-2NA (prior:manifest rows 182-183) | one phone under two designators (L3/L4 manual: NHL-2NA; L1/L2 manual, repair hints, schematics: NHL-2); no document states a difference | reading:dct4 |
| [N-Gage](dct4/n-gage-nem4/facts.yaml) `NEM-4` | `silicon.main_asic` | v2.4, code 4377001, marking F741973F (prior:matrix) | the Issue 2 list prints exactly that; Issue 1 and SB-004 give code 4370943; elsewhere 4377001 is v3.2 F751748A (the NHL-8 and NHL-10 bulletins) or 'V3.1' (the N-Gage QD's 1BQ_07 sheet); which die a late N-Gage carries is [U] | reading:dct4: doc:nem4/Iss2/02-nem4-parts p. 18; Iss1 p. 12; doc:nem4/SB/nem4-004_v6 p. 14 |
| [N-Gage QD](dct4/n-gage-qd-rh47/facts.yaml) `RH-47` | `silicon.rf` | PA 'RF3132' (prior:matrix) | RF3132 is the footprint name; code 4350403 is the Hitachi/Renesas PF08130B | reading:dct4: doc:rh47/Iss1/08-rh47-schem p. 18; 07-rh47-RF.book p. 12 |
| [3152](dct4/3152-rm61/facts.yaml) `RM-61`, [3155](dct4/3155-rm41/facts.yaml) `RM-41` | `silicon.main_asic` | main ASIC and companion blank (prior:manifest rows 190, 191); 'TIKU [H by .nep size]' (prior:work TIKU) | TIKUEDGE v1.11 LF C035 288UBGA + UEMEK2v0 in the parts lists (the matrix, slice 03, already has both rows) | reading:dct4 |
| [6111](dct4/6111-rm82/facts.yaml) `RM-82` | `silicon.main_asic` | 'TikuEDGE (TESP) v1.11' (prior:matrix) | also 'TikuEdge v2S' in the later spare-parts list; the board's LM3661 core supply (1.35 V / 1.05 V) is the one every v2-die board carries, so v2S is the likelier [D] | reading:dct4 |
| [6170](dct4/6170-rm47/facts.yaml) `RM-47`, [6170b](dct4/6170b-rm48/facts.yaml) `RM-48`, [7270](dct4/7270-rm8/facts.yaml) `RM-8` | `identity.label` | generation 'DCT4' (prior:matrix) | the system-module chapter: 'DCT4.5 generation baseband' | reading:dct4: 'doc:rm8' I2/07-sysmod p. 6 |
| [6650](dct4/6650-nhm1/facts.yaml) `NHM-1` | `silicon.main_asic` | 'TIKU' (prior:manifest row 204, and the prior work's account of the TIKU family) | TIKU_1.22, marking F751876C | reading:dct4: 'doc:nhm1' 02-nhm1-parts p. 15; schematics p. 11 |
| [6650](dct4/6650-nhm1/facts.yaml) `NHM-1` | `firmware.library` | '13.89' kept as an outlier among the 6650's versions (prior:work TIKU) | Nokia's own bulletin is titled 'Data package version 3.0 (MCU SW 13.89)': the version is real | reading:dct4 |
| [6650](dct4/6650-nhm1/facts.yaml) `NHM-1` | `silicon.companions` | companion UEMK 4.4 + AEM, no gauge (prior:matrix) | plus the LM3822 current gauge (N301, 4341165) | reading:dct4: schematics p. 13 |
| [6651](dct4/6651-nmm1/facts.yaml) `NMM-1` | `identity.radio` | network 'GSM' in prior:work's appendix (row 205), 'GSM+WCDMA' in its account of the TIKU family | no service document settles it | reading:dct4 |
| [7280](dct4/7280-rm14/facts.yaml) `RM-14` | `parts.bluetooth` | Bluetooth 'CSR BC02' (prior:matrix) | the schematic's Bluetooth sheet draws N6030 TJA4CHD13T_LF (4376355), ST's TJA4, the 6230's later part; the system-module chapter and the RF troubleshooting say BC02 -- two candidates | reading:dct4: 'doc:rm14' 08-RM14-schem p. 2 |
| [7600](dct4/7600-nmm3/facts.yaml) `NMM-3` | `silicon.main_asic` | 'TIKU 1.21', 'UEME v2.0' (prior:manifest row 209, and the prior work's account of the TIKU family) | 1.21 on the schematics, 1.23 in the text and in the spare-parts list (F751876D); one code 4377003 throughout | reading:dct4: 'doc:nmm3' 08-nmm3-schem p. 6; 07-nmm3-system p. 6; spare-parts list |
| [7600](dct4/7600-nmm3/facts.yaml) `NMM-3` | `silicon.rf` | 'GSM PA RF9212E5 (N960); WCDMA PA RF9203_E5 (N550)' (prior:matrix) | N550's code 4350385 is titled 'PW AMP RF9302E1 900/1800MHz' in the 6650's list, so N550 is the GSM amplifier and N960 (4350423, RF9212E5) the WCDMA one [D]; 'RF_AMP_RF9203_E5' is a footprint name | reading:dct4 |
| [8800 Sirocco](dct4/8800-sirocco-rm165/facts.yaml) `RM-165` | `boards.engine` | one companion and die text for RM-13, RM-33 and RM-165 (prior:manifest) | the Sirocco is a second board (1sza_05a, item references D200 / D400 / D401) with a 1024 Mbit mass memory, BC4 Bluetooth and a 2 Mpix camera | reading:dct4 |
| [8800 Sirocco](dct4/8800-sirocco-rm165/facts.yaml) `RM-165` | `boards.engine` | item references taken from a shifted column (prior:matrix) | the same pairing reads plausibly; D200 / D400 / D401 / N120 / N500 / N700 / N306 / N6157 / N6030 / N1210 are [D] | reading:dct4 |
| [3120 classic](bb5/3120-classic-rm365/facts.yaml) `RM-365` | `identity.names` | the full library has an entry '7610 RM-365' (census:bb5 misfiled members) | a 3120 classic type: the entry's one member has the size of the 3120 classic RM-365 package; the 7610 Supernova is RM-354 | reading:bb5; census:bb5 misfiled members |
| [6630](bb5/6630-rm1/facts.yaml) `RM-1` | `silicon.main_asic` | the 6630's application processor 'OMAP1710', 'OMAP1610' and 'Helen 2 (OMAP 1610)' (prior:work the hardware families) | the L3/L4 Issue 1 wording; Issue 2 prints OMAP1710 in those places, and no other manual of the batch prints OMAP1610 | reading:bb5: doc:rm1/Iss1/09-system p. 9, 22-23; doc:rm1/Iss2 p. 409, 422-423 |
| [7610 Supernova](bb5/7610-supernova-rm354/facts.yaml) `RM-354` | `silicon.main_asic` | RAP3GS v23.1 (the hardware matrix, which follows the manual's key-components table) | the schematic draws D2800 as RAPS_V3.03; the catalog reads the die from the schematic, as for the 3600 slide, the 7310 and the 7510 of the same engine (the family correction of corrections.yaml) | doc:rm352/Sch-354 p. 5; doc:rm352/L3L4 p. 105; reading:bb5 |
| [E71](bb5/e71-rm346/facts.yaml) `RM-346` | `identity.names` | the library files the type under 'N79 RM-346' (its archive's name; census:bb5 misfiled members) | the E71: the documents name RM-346 the E71 (RM-346, 357, 407, 493), the N79 is RM-348 / 349 / 350; the installers inside are named for RM-346 | reading:bb5: doc:rm346/Iss2 p. 1; doc:rm348/Iss2 p. 1 |
| [N81](bb5/n81-rm223/facts.yaml) `RM-223`, [N81 8GB](bb5/n81-8gb-rm179/facts.yaml) `RM-179` | `identity.names` | the library's archives name RM-179 'N81' and RM-223 'N81-3' | the documents give the 8 GB internal memory (an eMMC) to RM-179 and the microSD slot to RM-223 | reading:bb5: doc:rm179/Iss1 p. 15-16 |
| [N90](bb5/n90-rm42/facts.yaml) `RM-42` | `memory.nand_combo` | the prior:matrix row of the N90: a 256 + 256 Mbit combo, a BC3-ROM Bluetooth chip and the 6630's power amplifiers | the N90's own parts list: a 512 Mbit DDR + 512 Mbit NAND combo, a TI BRF6150 and other amplifiers; the row was read from a second component list in chapter 2 that is the 6630's | reading:bb5, Appendix F |
| [N91](bb5/n91-rm43/facts.yaml) `RM-43`, [N91](bb5/n91-rm158/facts.yaml) `RM-158` | `silicon.main_asic` | HELEN2 on the N91 (prior:work the hardware families; prior:matrix's row 'HELEN2ES2.0') | HELEN3 / OMAP1710: both schematic sets label D4800 HELEN3PS2.0_N3 and the board photographs show an OMAP 1710 marking; the parts list prints HELEN2ES2.0 | reading:bb5, Appendix E |
| [N91](bb5/n91-rm158/facts.yaml) `RM-158` | `identity.relations` | RM-158 = the N91 8 GB (prior:work, from a web source) | RM-158 is the GSM-only type without WLAN ('N91-5' 4 GB; 'N91-6 / RM-158R' on the 8 GB board); the N91 8GB ('N91-2', board 1ZP) is RM-43 | reading:bb5, Appendix E |

### Product by product: the images against the record and the documents (77)

| Products | About | The record or the documents | The images | Source |
|---|---|---|---|---|
| [30](dct4/30-tme3/facts.yaml) `TME-3`, [31](dct4/31-tme4/facts.yaml) `TME-4`, [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1`, [810](dct4/810-tfe4r/facts.yaml) `TFE-4R`, [1220](dct4/1220-nkc1/facts.yaml) `NKC-1`, [1260](dct4/1260-nkw1/facts.yaml) `NKW-1`, [2220](dct4/2220-rh40/facts.yaml) `RH-40`, [2220](dct4/2220-rh42/facts.yaml) `RH-42`, [2260](dct4/2260-rh39/facts.yaml) `RH-39`, [2260](dct4/2260-rh41/facts.yaml) `RH-41`, [3320](dct4/3320-npc1/facts.yaml) `NPC-1`, [3360](dct4/3360-npw1/facts.yaml) `NPW-1`, [3360](dct4/3360-npw1pa/facts.yaml) `NPW-1PA`, [3510](dct4/3510-nhm8/facts.yaml) `NHM-8`, [3590](dct4/3590-npm8/facts.yaml) `NPM-8`, [8310](dct4/8310-nhm7/facts.yaml) `NHM-7`, [8390](dct4/8390-nsb8/facts.yaml) `NSB-8` | `silicon.arm_core` | ARM7TDMI, big-endian, for every UPP die (prior:work the families) | every build of this product type sets up an MMU through coprocessor 15 -- the main id and cache-type registers read, the control register, the translation-table base, the domain register and a c15 register written; its builds carry no linker region table. What core runs that code, and whether it is reached, is not read [U] | census:dct4 core, against prior work |
| [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1`, [810](dct4/810-tfe4r/facts.yaml) `TFE-4R`, [3510](dct4/3510-nhm8/facts.yaml) `NHM-8`, [3510i](dct4/3510i-rh9/facts.yaml) `RH-9`, [3590](dct4/3590-npm8/facts.yaml) `NPM-8`, [8310](dct4/8310-nhm7/facts.yaml) `NHM-7`, [8390](dct4/8390-nsb8/facts.yaml) `NSB-8` | `silicon.dsp` | the MCU-DSP interface of this die class is the API (v1.x) (prior:work the families) | the builds name MDI tasks and drivers, and their DSP program has the head of the other UPP builds (count 0x00FE) | census:dct4 DSP programs |
| [1100](dct4/1100-rh18/facts.yaml) `RH-18` | `firmware.census` | prior work's DCT-4 MCU images 'all readable but one' (prior:work method) | 5 of this product type's 11 builds stay encrypted: the tools' own key recovery finds no key for them | census:dct4 decryption, against prior work |
| [1100](dct4/1100-rh36/facts.yaml) `RH-36` | `firmware.census` | prior work's DCT-4 MCU images 'all readable but one' (prior:work method) | 3 of this product type's 6 builds stay encrypted: the tools' own key recovery finds no key for them | census:dct4 decryption, against prior work |
| [1100](dct4/1100-rh38/facts.yaml) `RH-38`, [2300](dct4/2300-rm5/facts.yaml) `RM-5` | `firmware.census` | prior work's DCT-4 MCU images 'all readable but one' (prior:work method) | 2 of this product type's 7 builds stay encrypted: the tools' own key recovery finds no key for them | census:dct4 decryption, against prior work |
| [1220](dct4/1220-nkc1/facts.yaml) `NKC-1` | `firmware.census` | prior work's DCT-4 MCU images 'all readable but one' (prior:work method) | 3 of this product type's 7 builds stay encrypted: the tools' own key recovery finds no key for them | census:dct4 decryption, against prior work |
| [1260](dct4/1260-nkw1/facts.yaml) `NKW-1` | `firmware.census` | prior work's DCT-4 MCU images 'all readable but one' (prior:work method) | 1 of this product type's 5 builds stay encrypted: the tools' own key recovery finds no key for them | census:dct4 decryption, against prior work |
| [1680 classic](dct4/1680-classic-rm395/facts.yaml) `RM-395` | `firmware.library` | no package in the library (prior:manifest row 117) | the library's shelf 1680c RM-395.zip holds one package, RM-395_dp_00.34_ams_sw-05.61.exe, which opens to the build 05.61 (its image names RM-394) and carries no product-type file; the census attributes the package to RM-394 by its image, so its first statement on this type finds no shelf named for the model | census:dct4 per product type (the census of 2026-10-08, its package records) |
| [2220](dct4/2220-rh40/facts.yaml) `RH-40` | `firmware.census` | prior work's DCT-4 MCU images 'all readable but one' (prior:work method) | 6 of this product type's 8 builds stay encrypted: the tools' own key recovery finds no key for them | census:dct4 decryption, against prior work |
| [2220](dct4/2220-rh42/facts.yaml) `RH-42` | `firmware.census` | prior work's DCT-4 MCU images 'all readable but one' (prior:work method) | 3 of this product type's 5 builds stay encrypted: the tools' own key recovery finds no key for them | census:dct4 decryption, against prior work |
| [2260](dct4/2260-rh39/facts.yaml) `RH-39`, [2260](dct4/2260-rh41/facts.yaml) `RH-41` | `firmware.census` | prior work's DCT-4 MCU images 'all readable but one' (prior:work method) | 1 of this product type's 2 builds stay encrypted: the tools' own key recovery finds no key for them | census:dct4 decryption, against prior work |
| [2300](dct4/2300-rm4/facts.yaml) `RM-4` | `firmware.census` | prior work's DCT-4 MCU images 'all readable but one' (prior:work method) | 3 of this product type's 9 builds stay encrypted: the tools' own key recovery finds no key for them | census:dct4 decryption, against prior work |
| [2651](dct4/2651-rh54/facts.yaml) `RH-54` | `identity.relations` | the documents: the US variant of RH-53 (the 2650), one manual and one engine family for both | its two builds are its own and are not the 2650's kind. Its two packages name RH-54 in their product-type files, and the images spell RH-54 in their identity fields and their file names (rh54_03.780, rh54_05.230): the census's join of the builds to the type holds. They are images of 1.6 million bytes where RH-53's seven are of 5.6 million; their containers accept ten ASIC ids (0120 0121 1021 1120 1130 1131 1201 2140 2142 2201) where RH-53's accept six (0120 0121 1120 1130 1131 2142); their RAM marks are 0x00022000 and 0x000E0000 where RH-53's are 0x000C0000 and 0x03000000; and they spell their dates month first (10-26-04, 07-04-05) where RH-53's spell the day first | census:dct4 per product type (the census of 2026-10-08, its package and image records); survey:dossiers |
| [2680 slide](dct4/2680-slide-rm393/facts.yaml) `RM-393` | `firmware.library` | 5 packages; 2 MCU SW versions, 04.56 to 05.28 (prior:manifest row 92) | the census reads 14 packages on its shelf 2680s RM-393.zip, which carry the builds 04.56, 04.91, 05.28, 06.17: its last version is 06.17 (rm393_CareDP_50.0_06.17.exe, rm393_CareDP_50.10_06.17.exe) | census:dct4 per product type (the census of 2026-10-08, its package records) |
| [3220b](dct4/3220b-rh49/facts.yaml) `RH-49` | `firmware.library` | no package in the library (prior:manifest row 51) | the library's shelf 'doc:rh49' holds three installers whose product-type files name RH-49 (RH-49dp_v_1.00__mcu03.60.exe, RH-49dp_v_1.10__mcu03.60.exe, RH-49dp_v_2.00__mcu04.54.exe); the census opened them, and the cell firmware.census counts them | census:dct4 per product type (the census of 2026-10-08, its package records); survey:dossiers |
| [3510](dct4/3510-nhm8/facts.yaml) `NHM-8` | `identity.ui_platform` | S30, derived from the display class and the die (prior:manifest row 160) | Series 40: the builds are the 3510i's software line in monochrome and without Java, 41 of their 43 OS tasks the 3510i's and 14 or 15 the 2300's, none of the tasks the 2300 alone has | census:dct4 flash, names and platform, against prior work |
| [5140](dct4/5140-npl4/facts.yaml) `NPL-4` | `firmware.library` | no package in the library (prior:manifest row 53) | the library's shelf 'doc:npl4-5140b' holds three installers whose product-type files name NPL-4 (NPL-4_v_9_0_US_mcusw_3_10.exe, NPL-4_v_13_0_US_mcusw_3_15.exe, NPL-4_v_14_0_US_mcusw_3_16.exe); the census opened them, and the cell firmware.census counts them | census:dct4 per product type (the census of 2026-10-08, its package records); survey:dossiers |
| [5140i](dct4/5140i-rm104/facts.yaml) `RM-104` | `firmware.library` | 9 MCU SW versions, 03.33 to 04.91 (prior:manifest row 68) | the census reads nine builds of eight versions, 03.33 to 03.91 (31-05-05 to 01-06-07); none is a 04.91 | census:dct4 per product type (the census of 2026-10-08); survey:dossiers |
| [6310](dct4/6310-npe4/facts.yaml) `NPE-4`, [6310i](dct4/6310i-npl1/facts.yaml) `NPL-1`, [6510](dct4/6510-npm9/facts.yaml) `NPM-9`, [8910i](dct4/8910i-nhm4nx/facts.yaml) `NHM-4NX` | `firmware.library` | 2 packages in the library (prior:manifest) | the census walked the library root and found no package, manifest, image or shelf that names this product type | census:dct4 designators the images name |
| [6820](dct4/6820-rh26/facts.yaml) `RH-26` | `firmware.library` | no package in the library (prior:manifest row 61) | the library's shelf 6820b RH-26.zip holds 4 packages of the type (RH-26_dp_v_1.0_MCUSW3_92.exe, RH-26_dp_v_2.0_MCUSW4_83.exe, RH-26_dp_v_2.1_MCUSW5_86.exe, RH-26_dp_v_3.0_MCUSW5_90.exe); the census opened them, and the cell firmware.census counts them | census:dct4 per product type (the census of 2026-10-08, its package records) |
| [6822](dct4/6822-rm68/facts.yaml) `RM-68` | `firmware.library` | the type is not in the record's manifest (prior:manifest) | the library's shelf 6822b RM-68.zip holds 2 packages of the type (RM-68_dp_v_1_0_MCUSW4_48.exe, RM-68_dp_v_1_1_MCUSW4_48.exe); the census opened them, and the cell firmware.census counts them | census:dct4 per product type (the census of 2026-10-08, its package records) |
| [7250i](dct4/7250i-nhl4jx/facts.yaml) `NHL-4JX` | `parts.lights` | the system-module chapter puts both LED groups on the UEM's KLIGHT | the 5.41 build drives DLIGHT alone for both groups in every run, as the 6610i's does | survey:dossiers |
| [7710](dct4/7710-rm12/facts.yaml) `RM-12` | `firmware.library` | 10 MCU SW versions, 02.20 to 04.58 (prior:manifest row 214) | the cellular engine's builds are eight, of eight versions, V2.200 (spelled Vp2.200) to V2.310 by their identity blocks, and the application engine's cores 2.08.1 to 4.58.0 by their version records; '02.20' and '04.58' read as fragments of file names, rm12pr20702.200 and the China 5.0 package's MCU4.58.0 [S] | survey:7710 the identity blocks and the version records, against prior work |
| [7710](dct4/7710-rm12/facts.yaml) `RM-12` | `silicon.clocks` | OMAP clock 168 MHz (7710) (prior:work the Symbian models from public sources) | the APE's bootstrap sets DPLL1 to 150 MHz (12 MHz x 25 / 2) and runs the MPU and the DSP undivided, on every build: 150 MHz, as Nokia's chapters print | survey:7710 the core ROMs' bootstrap, against prior work |
| [8910](dct4/8910-nhm4/facts.yaml) `NHM-4` | `firmware.library` | 5 packages in the library (prior:manifest) | the census walked the library root and found no package, manifest, image or shelf that names this product type | census:dct4 designators the images name |
| [9300b](dct4/9300b-ra4/facts.yaml) `RA-4` | `firmware.library` | no package in the library (prior:manifest row 216) | the library's shelf 9300b RA-4.zip holds 2 packages of the type (RA4_LTA_Amer_522.7_1.0.exe, RA4_LTA_Amer_522.7_1.1.exe); the census opened them, and the cell firmware.census counts them | census:dct4 per product type (the census of 2026-10-08, its package records) |
| [Remote Camera](dct4/remote-camera-pt6/facts.yaml) `PT-6` | `silicon.family` | reading:dct3: 'other', a camera with a GSM engine, no platform | UPP_WD2 cores (18 builds): the image says what the package is | census:dct3 against prior work and the readings |
| [7380](dct4/7380-rm111/facts.yaml) `RM-111` | `identity.names` | Nokia 7380 (prior:manifest; the service documents) | the builds' product strings name Nokia 7280 for RM-111 | census:dct4 method (the probe identity) |
| [2690](bb5/2690-rm635/facts.yaml) `RM-635` | `firmware.census` | the subset's shelf '2730c RM-578.zip' and the package's name (rm578_CareDP_8.12_OperatorDP.exe) | one of this type's packages: its packing lists and 17 images name RM-635 (version 10.10) | census:bb5 misfiled members |
| [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578` | `firmware.census` | the subset's shelf '2730c RM-578.zip' and the package's name (rm578_CareDP_8.12_OperatorDP.exe) | the package's packing lists and its 17 images are the 2690's (RM-635, version 10.10): the census lists it under RM-635 | census:bb5 misfiled members |
| [3555](bb5/3555-rm257/facts.yaml) `RM-257` | `firmware.census` | the shelf '3555 RM-527' of the full library, where its package was staged from | the package 3555B_06.00_sw05.08.exe names RM-257 in its packing lists | census:bb5 misfiled members |
| [3555](bb5/3555-rm527/facts.yaml) `RM-527` | `firmware.census` | the shelf '3555 RM-527' of the full library | its one staged package, 3555B_06.00_sw05.08.exe, is the 3555b RM-257's by its packing lists: RM-527 itself is read from the listing alone (reading:bb5: probably RM-257 with two digits swapped [S]) | census:bb5 misfiled members; reading:bb5 |
| [6630](bb5/6630-rm1/facts.yaml) `RM-1` | `silicon.main_asic` | the documents: HELEN3 = OMAP1710 (the 6630's Issue 2 manual and every other manual of the line; reading:bb5 | the application engine's flash algorithm is 'OMAP1610 GBBM-1.8.1 ALG', and its containers accept hardware ids spelled 17100700 17100701 17100702 17100703 17100704: an id read as the OMAP1710's on a phone whose algorithm says OMAP1610 [D] | census:bb5 arrangement, SoC, surprises |
| [6680](bb5/6680-rm36/facts.yaml) `RM-36`, [6681](bb5/6681-rm57/facts.yaml) `RM-57`, [6682](bb5/6682-rm58/facts.yaml) `RM-58`, [N70](bb5/n70-rm99/facts.yaml) `RM-99`, [N90](bb5/n90-rm42/facts.yaml) `RM-42` | `silicon.main_asic` | the documents: HELEN3 = OMAP1710 (the 6630's Issue 2 manual and every other manual of the line; reading:bb5 | the application engine's flash algorithm is 'OMAP1610 GBBM-1.8.1 ALG', and its containers accept hardware ids spelled 17100700 17100701 17100702 17100703: an id read as the OMAP1710's on a phone whose algorithm says OMAP1610 [D] | census:bb5 arrangement, SoC, surprises |
| [N70](bb5/n70-rm84/facts.yaml) `RM-84`, [N72](bb5/n72-rm180/facts.yaml) `RM-180` | `silicon.main_asic` | the documents: HELEN3 = OMAP1710 (the 6630's Issue 2 manual and every other manual of the line; reading:bb5 | the application engine's flash algorithm is 'OMAP1610 FORMAT ALG' and 'OMAP1610 GBBM-1.8.1 ALG', and its containers accept hardware ids spelled 00000000 16100700 16100701 16100702 17100700 17100701 17100702 17100703 17100704 17100708: an id read as the OMAP1710's on a phone whose algorithm says OMAP1610 [D] | census:bb5 arrangement, SoC, surprises |
| [N80](bb5/n80-rm92/facts.yaml) `RM-92` | `firmware.census` | the subset's shelf 'N80 RM-92.zip' | it also holds RM-91_America_PR_dp_v14.00_SW4.0623.0.42.exe, the N80 RM-91 by its manifest | census:bb5 misfiled members |
| [N91](bb5/n91-rm43/facts.yaml) `RM-43`, [N91](bb5/n91-rm158/facts.yaml) `RM-158` | `silicon.main_asic` | HELEN2 (prior:work the hardware families); HELEN3 (the schematics); HELEN2ES2.0 (the parts list) | the application engine's flash algorithm is OMAP1710's ('OMAP1710 UNISTORE-II-1.2.1 ALG') and its containers accept the hardware ids of the other OMAP1710 phones: three readings, which die the board carries is the documents' to confirm | census:bb5 arrangement, SoC, against prior work and the readings |
| [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586`, [7020](bb5/7020-rm497/facts.yaml) `RM-497`, [C3-00](bb5/c3-00-rm614/facts.yaml) `RM-614`, [X2-00](bb5/x2-00-rm618/facts.yaml) `RM-618`, [X2-01](bb5/x2-01-rm709/facts.yaml) `RM-709` | `silicon.main_asic` | BCM21351 'Juno' (the documents, reading:bb5) | BB5 containers (the BB5 token, XSR 1.6, MuxOneNAND, the loaders ADA and RAP3NAND, a cellular software partition MCUSW) with no DSP partition; the software's one hardware driver file is hw_brcm_21331.c: both stand, the container's platform and the board's chip | census:bb5 image platform, against prior work and the readings |

Beside these, 101 conflicts of Nokia's documents with each other are kept in the products' files (`open_questions.conflicts`), both readings each.
<!-- @generated end products-corrections -->

## Changing it

- Edit `facts.yaml`, `builds.yaml`, `hardware.yaml` or `sources.yaml`, then write the generated files and check
  (CONTRIBUTING.md):

  ```text
  cargo catalog gen     index.yaml, the pages' tables, ATTRIBUTION.yaml and the YAML in its canonical form
  cargo catalog check   writes nothing; fails on any finding or stale file
  ```

  Commit the YAML and the generated files together. The tool refuses a key the schema does not know, a statement or a
  value without its evidence tag, a folder whose name does not follow its model and designator, a `hardware` entry
  that names no item of the inventory or no cell, an inventory item no product carries, an id a statement cites that
  `sources.yaml` does not list, and a source nothing cites.
- A new product type: a new folder with its two files, under the generation its images are of. A product type of no
  generation is a row of `corrections.yaml` (`other_platforms`), not a folder.
- A new source: an entry of `sources.yaml` (a measurement, a web page, a set of Nokia's documents by its models and
  product types), cited by its id. A document is identified by its title, issue, chapter and page, and quoted only
  briefly, where a statement rests on its words.
- A fact that contradicts a statement already there is added beside it, with its evidence, and the conflict is named
  in `open_questions.conflicts`. Nothing is deleted to make a cell agree with itself.
