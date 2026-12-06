<!-- SPDX-License-Identifier: MPL-2.0 -->

# `dct4/` — the DCT-4 generation

The product types whose firmware packages are of Nokia's DCT-4 platform, the Phoenix data package formats of that
line, as the census classifies a package (`census:dct4 image platform`). One folder per product type,
`<model>-<designator>`, laid out as [the data's front page](../README.md) says, under [the schema](../SCHEMA.md). The
pictures are Nokia's, kept in ngfxe-assets: see
[its notice](https://github.com/defteame/ngfxe-assets/blob/main/NOTICE.md).

Three families, each the line of the main (cellular) ASIC, a field of each product:

| Family | The main ASIC | What it runs | Its page |
|---|---|---|---|
| `upp` | UPP8M, UPP4M, UPP2M and the single-chip UPPCosto: an ARM7 MCU and one Lead3 DSP | Series 30 and Series 40; also the cellular engine of the two-node phones, beside an OMAP1510 application processor (`upp + omap1`: Series 60, 80 and 90), and of the phones with an auxiliary audio DSP (`upp + da250`) | [`family-upp.md`](family-upp.md) |
| `wd2` | UPP_WD2: the UPP with a "PDA" half, an ARM9 MCU with an MMU and one Lead3 DSP | Symbian Series 60, 1st and 2nd Edition | — |
| `tiku` | TIKU and TIKUEDGE: an ARM9 MCU and two Lead3 DSPs | Series 40, 1st to 3rd Edition | [`family-tiku.md`](family-tiku.md) |

**Nokia's label "DCT4.5" is not a folder**: its documents print it for TIKU phones and for late UPP8M phones alike,
and "DCT4" for phones the hardware matrix calls DCT4.5. It is a field of the product (`identity.label`).

**Firmware.** The census (`census:dct4`) read the whole DCT-4 library: a product type's builds are in its
`builds.yaml`, and what its images say of its hardware stands in its `facts.yaml` beside what the documents say. The
library's CDMA shelves are locked, so most CDMA product types have no build here.

**DCT-4 phones in the other libraries.** The BB5 library holds seven product types whose images are DCT-4's — the
5030, the 8800, the 8800 Sirocco, the 2600 classic, the 7070 Prism, the 7270 and the 7380 — and the DCT-3 collection
holds DCT-4-era CDMA and TDMA packages and data packages (`census:bb5`, `census:dct3`). They are filed here, where
their images put them. Two product types are known from those libraries alone: the PT-6 and the DTE-1, terminals with
a GSM engine. A package count that is not the record's is a `library` row with no record row number in the product's
`builds.yaml`.

<!-- @generated begin products-counts: `cargo xtask catalog gen` -->
223 product types. The firmware census read 785 distinct builds for 164 of them (1039 rows: a shared build is listed under each type it serves); 30 with their packages on locked shelves, 1 with packages and no build read, 28 with no firmware in the library. The record's manifest and the other libraries' listings count 1907 packages.

| Family | Product types | Car phones and terminals | With an application processor | With an auxiliary DSP | With builds | Build rows |
|---|---:|---:|---:|---:|---:|---:|
| `upp` | 180 | 6 | 7 | 2 | 130 | 735 |
| `wd2` | 14 | 1 | 0 | 1 | 14 | 157 |
| `tiku` | 28 | 0 | 0 | 0 | 19 | 145 |
| `unknown` | 1 | 1 | 0 | 0 | 1 | 2 |
| **all** | 223 | 8 | 7 | 3 | 164 | 1039 |

Service documents behind the cells: full 179, partial 21, sibling 4, none 19.

Photos: 134 product types with pictures of their own, 571 pictures (Nokia press photo 323, picture from Nokia's site 248); 53 showing a related product type's (`same_as`); 36 none.
<!-- @generated end products-counts -->

Every product type is a row of [`index.yaml`](../index.yaml), which the catalog browser shows as a table; the
generation's chips and parts are rows of [`hardware.yaml`](../hardware.yaml), read across in
[the overview](../OVERVIEW.md).
