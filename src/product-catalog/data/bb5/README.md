<!-- SPDX-License-Identifier: MPL-2.0 -->

# `bb5/` — the BB5 generation

The product types whose firmware packages are of Nokia's BB5 platform, as the census classifies a package
(`census:bb5 image platform`): BB5 containers, a table of contents and partitions on NOR, NAND, MuxOneNAND or MMC. One
folder per product type, `<model>-<designator>`, laid out as [the data's front page](../README.md) says, under
[the schema](../SCHEMA.md). No BB5 folder has pictures.

Two families, each the line of the main (cellular) die, a field of each product:

| Family | The main die | What it runs |
|---|---|---|
| `rap` | the RAP line: RAPGSM, RAP3G, RAP3GS and RAPS, RAPS2, RAPIDO, RAPIDO YAWE, RAPUYAMA — an ARM926- or ARM11-class core (by the code) and one DSP whose program is a partition of its own | Series 40 and S60 (2nd Edition FP2 to 5th, Symbian^3): the whole phone on a one-node board, the modem (CMT) on a two-node board beside an application processor — HELEN3 (OMAP1710: `rap + omap1`), OMAP2420 (`rap + omap2`) or the Nomadik STn8815 (`rap + nomadik`) |
| `juno` | the Juno die, a Broadcom single chip (BCM21351 by the documents), in BB5's containers with no DSP partition | Series 40 (five late phones) |

Nokia's labels ("BB5.0", "BB5.41", "BB5.44", "HW51", "HW53") are a field of the product (`identity.label`), not a
folder.

**Three depths.** The census (`census:bb5`) read the BB5 library at three depths, and each folder says which
(`summary.depth`): `full`, every package read; `sampled`, one to four packages read; `listed`, the archives' names and
folders alone, nothing opened. A product type's `builds.yaml` lists the builds its read packages carry; the listing's
counts (packages, the versions their names spell) are its `library` row. The documents' cells come from the BB5
service documents (`reading:bb5`): some product types read chapter by chapter, the others at the depth of the
key-components tables and the schematics' labels.

**Never here**: BB5's signing, certificates or keys, or a security partition's content (its name only).

<!-- @generated begin products-counts: `cargo xtask catalog gen` -->
204 product types. The firmware census read 752 distinct builds for 195 of them (826 rows: a shared build is listed under each type it serves); 9 with packages and no build read. The libraries' listings count 7798 packages.

| Family | Product types | Car phones and terminals | With an application processor | With an auxiliary DSP | With builds | Build rows |
|---|---:|---:|---:|---:|---:|---:|
| `rap` | 199 | 0 | 37 | 0 | 190 | 810 |
| `juno` | 5 | 0 | 0 | 0 | 5 | 16 |
| **all** | 204 | 0 | 37 | 0 | 195 | 826 |

Service documents behind the cells: full 184, partial 3, sibling 12, none 5.

Photos: none.
<!-- @generated end products-counts -->

Every product type is a row of [`index.yaml`](../index.yaml), which the catalog browser shows as a table; the
generation's chips and parts are rows of [`hardware.yaml`](../hardware.yaml), read across in
[the overview](../OVERVIEW.md).
