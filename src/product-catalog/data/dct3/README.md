<!-- SPDX-License-Identifier: MPL-2.0 -->

# `dct3/` — the DCT-3 generation

The product types whose firmware packages are of Nokia's DCT-3 platform, as the census classifies a package
(`census:dct3 image platform`): the MCU image in FIASCO flash files (or raw) with a DCT-3 version block, mapped at
`0x200000`, its language packs above it. One folder per product type, `<model>-<designator>`, laid out as
[the data's front page](../README.md) says, under [the schema](../SCHEMA.md). No DCT-3 folder has pictures.

One family, `mad`: the MAD line, the main ASIC of every DCT-3 phone.

| Family | The main ASIC | What it runs |
|---|---|---|
| `mad` | MAD2 (two boards, a parallel COBBA_GJ), MAD2PR1 (one board, a serial COBBA_GJP: "DCT3.5" by its manuals), MAD2WD1 (one board, HAGAR's 26 MHz); MAD1 (TDMA/AMPS) and MAD4 (CDMA): an ARM RISC MCU (ARMv4T, big-endian, no MMU by the code) and a TI LEAD (C54x) DSP with its program in mask ROM | phones announced from 1997 to 2002; a second processor on two of them (the 9110's PDA side, an AMD Elan SC450: `mad + elan`; the 5510's UI module MU4, a microcontroller and a music DSP: `mad + mu4`) |

**Read whole.** The census (`census:dct3`) read the collection whole (every folder's `summary.depth` is `full`): every
MCU image carries exactly one run of C54x code, the part the MCU uploads to the DSP beside its mask ROM, which no
package holds. The documents' cells come from the DCT-3 service manuals (`reading:dct3`).

**Other generations in the collection.** Its DCT-4-era CDMA packages and data packages are under their
[`dct4/`](../dct4/README.md) folders. The pre-DCT-3 products (the 3110, the 6080 car phone, the 9000's PDA software)
and a car kit's firmware are rows of `corrections.yaml`, listed as other platforms under
[Corrections to the record](../README.md#corrections-to-the-record).

<!-- @generated begin products-counts: `cargo xtask catalog gen` -->
40 product types. The firmware census read 127 distinct builds for 32 of them (127 rows: a shared build is listed under each type it serves); 8 with packages and no build read. The libraries' listings count 189 packages.

| Family | Product types | Car phones and terminals | With an application processor | With an auxiliary DSP | With builds | Build rows |
|---|---:|---:|---:|---:|---:|---:|
| `mad` | 40 | 2 | 1 | 1 | 32 | 127 |
| **all** | 40 | 2 | 1 | 1 | 32 | 127 |

Service documents behind the cells: full 37, sibling 1, none 2.

Photos: none.
<!-- @generated end products-counts -->

Every product type is a row of [`index.yaml`](../index.yaml), which the catalog browser shows as a table; the
generation's chips and parts are rows of [`hardware.yaml`](../hardware.yaml), read across in
[the overview](../OVERVIEW.md).
