<!-- SPDX-License-Identifier: MPL-2.0 -->

# Hardware coverage

This page shows what the emulator covers of the hardware the
[product catalog](../../src/product-catalog/data/README.md) lists. It is for contributors.

[Phones as data](phones-as-data.md#the-product-catalog) describes the product catalog and the emulator's own data. The
pages of the [`upp`](families/upp.md), [`tiku`](families/tiku.md) and [`wd2`](families/wd2.md) families say what ngfxe
builds of them.

`cargo xtask gen emulation` writes the four blocks marked `@generated` from the catalog's facts and the emulator's data
(`src/emulator/data/`). Its `--check` fails on a stale block. The blocks hold every table below the table of statuses,
with some headings and lines of text. The rest of the page is written by hand.

On this page:

- the [statuses and cost classes](#statuses-and-cost-classes);
- each generation's [classes of board](#the-classes-of-board);
- [what each product type costs](#what-each-product-type-costs) to emulate;
- [what each model still to write unlocks](#what-to-write-by-what-it-unlocks);
- [where everything lands](#where-each-kind-of-work-lands).

## Statuses and cost classes

Every family, node and item of the catalog's hardware inventory has a status in the emulator's data
(`src/emulator/data/hardware.yaml`). The status says what a product type that carries it still costs:

| Status | Means | Costs |
|---|---|---|
| `modelled` | a model runs today; the row names its crate, and an item's row also the code | nothing |
| `reusable` | an existing model serves it once data rows are added | nothing |
| `no-model` | nothing the software sees: an amplifier with an enable pin, a regulator | nothing |
| `part-model` | a part model to write | P |
| `block-revision` | a revision of a modelled die's blocks | R |
| `core-variant`, `node` | a variant of a modelled core, or a node crate | N |
| `family` | written with its family: the node, its blocks, its products | F |
| `unknown` | not identified well enough to say | nothing yet: the class is a floor, unless it is of the kind `driver` |
| `out-of-scope` | outside the implementation scope | nothing |

A product type's cost class is the dearest of what it carries that counts:

- D: data only;
- P: data and part models;
- R: a block revision;
- N: a node crate or a core variant;
- F: a family.

Each kind of item says in `needs` which of its items count:

- every item, for most kinds;
- only the cheapest, for the battery packs, the display drivers and the hardware block address tables;
- none, for the other drivers the builds name (`driver`).

A `+` marks a floor. It means that something of the product type is unknown, so more may be owed.

A class covers all the product type's documented variants. It says nothing of the board data every phone needs (its
keys, its wiring, its content limits).

### Scope and order

A `modelled` item may name, in `measured_on`, the product types its model was measured on. Another product type that
carries it owes nothing for it either, but its row says whose model it assumes `[S]`: `nothing ([S] assumed: the RH-19
model)`, until a run on one of its own builds adds it to the list.

The implementation scope leaves out the CDMA and TDMA phones, the car phones and terminals (`scope:radio`) and the
`juno` family (`scope:juno`).

The generations follow in order: DCT-4 and DCT-4.5, then BB5, then DCT-3 (`scope:order`). No BB5 phone is built while
BB5's security model is out of scope (`scope:bb5-security`). For BB5 and DCT-3, the tables below are a count of needs,
not a plan. What matters there is where each thing lands.

## The classes of board

The tables below give each generation's distinct arrangements of nodes, boards, cores and DSPs, memory and media, and
links between processors. Each row says how many product types are of it and names one of them. `[U]` in a cell means
that no item of that kind is read for those product types. In the Nodes column, it means that no node is read.

<!-- @generated begin coverage-classes: `cargo xtask gen emulation` -->

### `dct3/` (40 product types)

#### Processor nodes

Every arrangement of processor nodes: the cellular node, then an application or auxiliary node. 3 distinct.

| Nodes | Product types | In scope | With builds read | Example |
|---|---:|---:|---:|---|
| mad | 38 | 28 | 30 | [2100](../../src/product-catalog/data/dct3/2100-nam2/facts.yaml) `NAM-2` |
| mad + elan | 1 | 1 | 1 | [9110](../../src/product-catalog/data/dct3/9110-rae2/facts.yaml) `RAE-2` |
| mad + mu4 | 1 | 1 | 1 | [5510](../../src/product-catalog/data/dct3/5510-npm5/facts.yaml) `NPM-5` |

#### Boards: nodes, main ASICs and PMICs

Every combination of processor nodes, main ASIC or application processor, and PMIC. 8 distinct.

| Nodes | Main ASIC, application processor | PMIC | Product types | In scope | With builds read | Example |
|---|---|---|---:|---:|---:|---|
| mad | MAD2WD1 | CCONT | 16 | 15 | 16 | [2100](../../src/product-catalog/data/dct3/2100-nam2/facts.yaml) `NAM-2` |
| mad | MAD2 (rom3, rom4) | CCONT | 10 | 9 | 10 | [5110](../../src/product-catalog/data/dct3/5110-nse1/facts.yaml) `NSE-1` |
| mad | MAD4 | CCONT | 6 | 0 | 0 | [5170](../../src/product-catalog/data/dct3/5170-nsd1fx/facts.yaml) `NSD-1FX` |
| mad | MAD1 | CCONT | 2 | 0 | 0 | [5120](../../src/product-catalog/data/dct3/5120-nsc1/facts.yaml) `NSC-1` |
| mad | MAD2PR1 | CCONT | 2 | 2 | 2 | [3210](../../src/product-catalog/data/dct3/3210-nse8/facts.yaml) `NSE-8` |
| mad | [U] | [U] | 2 | 2 | 2 | [unknown](../../src/product-catalog/data/dct3/unknown-npb1bb/facts.yaml) `NPB-1BB` |
| mad + elan | MAD2 (rom3, rom4) | CCONT | 1 | 1 | 1 | [9110](../../src/product-catalog/data/dct3/9110-rae2/facts.yaml) `RAE-2` |
| mad + mu4 | MAD2WD1 | CCONT | 1 | 1 | 1 | [5510](../../src/product-catalog/data/dct3/5510-npm5/facts.yaml) `NPM-5` |

#### Cores and DSPs

Every combination of core, by what the code does, and DSP arrangement. 4 distinct.

| Nodes | Core | DSP | Product types | In scope | With builds read | Example |
|---|---|---|---:|---:|---:|---|
| mad | ARM7TDMI, big-endian, no MMU | the MAD's C54x DSP: mask ROM and an uploaded run | 30 | 28 | 30 | [2100](../../src/product-catalog/data/dct3/2100-nam2/facts.yaml) `NAM-2` |
| mad | [U] | [U] | 8 | 0 | 0 | [5120](../../src/product-catalog/data/dct3/5120-nsc1/facts.yaml) `NSC-1` |
| mad + elan | ARM7TDMI, big-endian, no MMU | the MAD's C54x DSP: mask ROM and an uploaded run | 1 | 1 | 1 | [9110](../../src/product-catalog/data/dct3/9110-rae2/facts.yaml) `RAE-2` |
| mad + mu4 | ARM7TDMI, big-endian, no MMU | the MAD's C54x DSP: mask ROM and an uploaded run | 1 | 1 | 1 | [5510](../../src/product-catalog/data/dct3/5510-npm5/facts.yaml) `NPM-5` |

#### Memory and media

Every combination of flash and RAM arrangement and memory card. 10 distinct.

| Flash, RAM, mass memory | Card | Product types | In scope | With builds read | Example |
|---|---|---:|---:|---:|---|
| a serial EEPROM / 8 Mbit NOR / SRAM | [U] | 10 | 8 | 8 | [5110](../../src/product-catalog/data/dct3/5110-nse1/facts.yaml) `NSE-1` |
| 16 Mbit NOR / SRAM | [U] | 8 | 8 | 8 | [2100](../../src/product-catalog/data/dct3/2100-nam2/facts.yaml) `NAM-2` |
| 16 Mbit NOR / a serial EEPROM / SRAM | [U] | 8 | 3 | 5 | [3210](../../src/product-catalog/data/dct3/3210-nse8/facts.yaml) `NSE-8` |
| 32 Mbit NOR / SRAM | [U] | 5 | 5 | 5 | [3330](../../src/product-catalog/data/dct3/3330-nhm6/facts.yaml) `NHM-6` |
| 16 Mbit NOR / a serial EEPROM / 8 Mbit NOR / SRAM | [U] | 2 | 0 | 0 | [5120](../../src/product-catalog/data/dct3/5120-nsc1/facts.yaml) `NSC-1` |
| SRAM | [U] | 2 | 2 | 2 | [3350](../../src/product-catalog/data/dct3/3350-nhm9/facts.yaml) `NHM-9` |
| [U] | [U] | 2 | 2 | 2 | [unknown](../../src/product-catalog/data/dct3/unknown-npb1bb/facts.yaml) `NPB-1BB` |
| 16 Mbit NOR / 32 Mbit NOR / SRAM | [U] | 1 | 1 | 1 | [5510](../../src/product-catalog/data/dct3/5510-npm5/facts.yaml) `NPM-5` |
| 16 Mbit NOR / 32 Mbit NOR / a serial EEPROM / SRAM | [U] | 1 | 1 | 1 | [7110](../../src/product-catalog/data/dct3/7110-nse5/facts.yaml) `NSE-5` |
| 32 Mbit NOR / a serial EEPROM / SRAM | [U] | 1 | 0 | 0 | [8270](../../src/product-catalog/data/dct3/8270-nsd5/facts.yaml) `NSD-5` |

#### Links between processors

The product types with more than one processor node, by the link between the nodes. 2 distinct.

| Nodes | Link | Product types | In scope | With builds read | Example |
|---|---|---:|---:|---:|---|
| mad + elan | FBUS or a UART to a second processor (DCT-3) | 1 | 1 | 1 | [9110](../../src/product-catalog/data/dct3/9110-rae2/facts.yaml) `RAE-2` |
| mad + mu4 | FBUS or a UART to a second processor (DCT-3) | 1 | 1 | 1 | [5510](../../src/product-catalog/data/dct3/5510-npm5/facts.yaml) `NPM-5` |

### `dct4/` (223 product types)

#### Processor nodes

Every arrangement of processor nodes: the cellular node, then an application or auxiliary node. 7 distinct.

| Nodes | Product types | In scope | With builds read | Example |
|---|---:|---:|---:|---|
| upp | 171 | 125 | 134 | [30](../../src/product-catalog/data/dct4/30-tme3/facts.yaml) `TME-3` |
| tiku | 28 | 19 | 19 | [6111](../../src/product-catalog/data/dct4/6111-rm82/facts.yaml) `RM-82` |
| wd2 | 13 | 12 | 13 | [3230](../../src/product-catalog/data/dct4/3230-rm51/facts.yaml) `RM-51` |
| upp + omap1 | 7 | 7 | 6 | [6620](../../src/product-catalog/data/dct4/6620-nhl12/facts.yaml) `NHL-12` |
| upp + da250 | 2 | 2 | 2 | [3300](../../src/product-catalog/data/dct4/3300-nem1/facts.yaml) `NEM-1` |
| [U] | 1 | 0 | 1 | [D211](../../src/product-catalog/data/dct4/d211-dte1/facts.yaml) `DTE-1` |
| wd2 + da250 | 1 | 1 | 1 | [N-Gage](../../src/product-catalog/data/dct4/n-gage-nem4/facts.yaml) `NEM-4` |

#### Boards: nodes, main ASICs and PMICs

Every combination of processor nodes, main ASIC or application processor, and PMIC. 57 distinct.

| Nodes | Main ASIC, application processor | PMIC | Product types | In scope | With builds read | Example |
|---|---|---|---:|---:|---:|---|
| upp | UPP8M v6.x | UEMCLite (LITTI, Liteplus) | 30 | 30 | 22 | [1680 classic](../../src/product-catalog/data/dct4/1680-classic-rm394/facts.yaml) `RM-394` |
| upp | UPP8M v2.x | UEMK | 23 | 12 | 15 | [30](../../src/product-catalog/data/dct4/30-tme3/facts.yaml) `TME-3` |
| tiku | TIKUEDGE v1.x | UEMEK | 11 | 7 | 7 | [6170](../../src/product-catalog/data/dct4/6170-rm47/facts.yaml) `RM-47` |
| upp | UPP8M v1.x | UEM (v4.x, v6.0) | 10 | 6 | 10 | [610](../../src/product-catalog/data/dct4/610-tfe4/facts.yaml) `TFE-4` |
| upp | a UPP die no document read names | [U] | 10 | 7 | 10 | [31](../../src/product-catalog/data/dct4/31-tme4/facts.yaml) `TME-4` |
| upp | UPP8M v4.x | UEMEK | 9 | 9 | 9 | [5140i](../../src/product-catalog/data/dct4/5140i-rm104/facts.yaml) `RM-104` |
| upp | UPPCosto v1.3 | UEMCLite (LITTI, Liteplus) | 8 | 8 | 6 | [1112](../../src/product-catalog/data/dct4/1112-rh94/facts.yaml) `RH-94` |
| upp | UPP2M v2.x | UEMCLite (LITTI, Liteplus) | 7 | 7 | 6 | [1110](../../src/product-catalog/data/dct4/1110-rh70/facts.yaml) `RH-70` |
| upp | UPP8M v3.x | UEMK_EDGE | 7 | 7 | 7 | [3100b](../../src/product-catalog/data/dct4/3100b-rh50/facts.yaml) `RH-50` |
| upp | UPP4M v3 | UEMCLite (LITTI, Liteplus) | 6 | 6 | 6 | [6030](../../src/product-catalog/data/dct4/6030-rm74/facts.yaml) `RM-74` |
| upp | UPP8M v3.x | UEMK | 6 | 1 | 1 | [6200](../../src/product-catalog/data/dct4/6200-npl3/facts.yaml) `NPL-3` |
| upp | UPP v2.3 / v2.4 (UPP4M v2) | UEM (v4.x, v6.0) | 5 | 0 | 5 | [2220](../../src/product-catalog/data/dct4/2220-rh40/facts.yaml) `RH-40` |
| upp | UPP2M v1.0 / UPP2M v2.x | UEMK | 5 | 5 | 5 | [1100](../../src/product-catalog/data/dct4/1100-rh18/facts.yaml) `RH-18` |
| tiku | TIKUEDGE v2.0 | UEMEK | 4 | 1 | 1 | [7380](../../src/product-catalog/data/dct4/7380-rm111/facts.yaml) `RM-111` |
| upp | UPP8M v2.x | UEM (v4.x, v6.0) | 4 | 1 | 1 | [7210](../../src/product-catalog/data/dct4/7210-nhl4/facts.yaml) `NHL-4` |
| upp | UPP8M v2.x | UEMK / UEM (v4.x, v6.0) | 4 | 3 | 3 | [2600](../../src/product-catalog/data/dct4/2600-rh59/facts.yaml) `RH-59` |
| upp | UPP8M v2.x | UEMK / UEMC | 4 | 3 | 4 | [2650](../../src/product-catalog/data/dct4/2650-rh53/facts.yaml) `RH-53` |
| upp | UPP8M v4.x | UEMC | 4 | 1 | 1 | [6822](../../src/product-catalog/data/dct4/6822-rm69/facts.yaml) `RM-69` |
| upp | the die behind ASIC id 2293 | [U] | 4 | 4 | 4 | [1202](../../src/product-catalog/data/dct4/1202-rh112/facts.yaml) `RH-112` |
| tiku | TIKUEDGE v1.x | [U] | 3 | 3 | 3 | [6170](../../src/product-catalog/data/dct4/6170-rm85/facts.yaml) `RM-85` |
| upp | UPP v2.3 / v2.4 (UPP4M v2) | UEMK | 3 | 0 | 3 | [1220](../../src/product-catalog/data/dct4/1220-nkc1/facts.yaml) `NKC-1` |
| upp | UPP4M v3 / UPP4M v4.3 | UEMCLite (LITTI, Liteplus) | 3 | 3 | 3 | [2610](../../src/product-catalog/data/dct4/2610-rh86/facts.yaml) `RH-86` |
| upp | UPP8M v3.x | UEMEK | 3 | 3 | 3 | [3220](../../src/product-catalog/data/dct4/3220-rh37/facts.yaml) `RH-37` |
| upp | UPP8M v4.x | UEMK | 3 | 0 | 0 | [3125](../../src/product-catalog/data/dct4/3125-rh61/facts.yaml) `RH-61` |
| wd2 | UPP_WD2 v3.2 | UEMEK | 3 | 3 | 3 | [3230](../../src/product-catalog/data/dct4/3230-rm51/facts.yaml) `RM-51` |
| wd2 | UPP_WD2 v3.2 | UEMEK / UEME | 3 | 3 | 3 | [6260](../../src/product-catalog/data/dct4/6260-rm25/facts.yaml) `RM-25` |
| tiku | TIKUEDGE v1.x | UEME | 2 | 2 | 2 | [6230](../../src/product-catalog/data/dct4/6230-rh12/facts.yaml) `RH-12` |
| tiku | TIKUEDGE v1.x / TIKUEDGE v2.0 | UEMEK | 2 | 2 | 2 | [6111](../../src/product-catalog/data/dct4/6111-rm82/facts.yaml) `RM-82` |
| tiku | [U] | [U] | 2 | 0 | 0 | [6152](../../src/product-catalog/data/dct4/6152-rm96/facts.yaml) `RM-96` |
| upp | UPP8M v2.x / UPP8M v1.x | UEMK / UEM (v4.x, v6.0) | 2 | 2 | 2 | [6510](../../src/product-catalog/data/dct4/6510-npm9/facts.yaml) `NPM-9` |
| upp | UPP8M v3.x / UPP8M v4.x | UEMEK | 2 | 2 | 2 | [5140](../../src/product-catalog/data/dct4/5140-npl4/facts.yaml) `NPL-4` |
| upp | UPP8M v4.x / UPP8M v6.x | UEMEK | 2 | 2 | 2 | [6070](../../src/product-catalog/data/dct4/6070-rm166/facts.yaml) `RM-166` |
| upp + omap1 | OMAP1510 (HELEN) / StUF (stacked UPP + flash) | UEMEK | 2 | 2 | 2 | [9300](../../src/product-catalog/data/dct4/9300-rae6/facts.yaml) `RAE-6` |
| upp + omap1 | UPP8M v3.x / UPP8M v4.x / OMAP1510 (HELEN) | UEMK_EDGE / UEMC | 2 | 2 | 1 | [9500](../../src/product-catalog/data/dct4/9500-ra2/facts.yaml) `RA-2` |
| wd2 | UPP_WD2 v2.x / UPP_WD2 v3.2 | UEMK | 2 | 2 | 2 | [3650](../../src/product-catalog/data/dct4/3650-nhl8/facts.yaml) `NHL-8` |
| wd2 | UPP_WD2 v3.2 | UEMK | 2 | 2 | 2 | [N-Gage QD](../../src/product-catalog/data/dct4/n-gage-qd-rh29/facts.yaml) `RH-29` |
| [U] | [U] | [U] | 1 | 0 | 1 | [D211](../../src/product-catalog/data/dct4/d211-dte1/facts.yaml) `DTE-1` |
| tiku | TIKU v1.2x (WCDMA) | UEME | 1 | 1 | 1 | [7600](../../src/product-catalog/data/dct4/7600-nmm3/facts.yaml) `NMM-3` |
| tiku | TIKU v1.2x (WCDMA) | UEMK / AEM | 1 | 1 | 1 | [6650](../../src/product-catalog/data/dct4/6650-nhm1/facts.yaml) `NHM-1` |
| tiku | TIKU v1.2x (WCDMA) | [U] | 1 | 1 | 1 | [6651](../../src/product-catalog/data/dct4/6651-nmm1/facts.yaml) `NMM-1` |
| tiku | TIKUEDGE v1.x / TIKUEDGE v2.0 | [U] | 1 | 1 | 1 | [6230i](../../src/product-catalog/data/dct4/6230i-rm73/facts.yaml) `RM-73` |
| upp | UPP4M v3 | UEMC | 1 | 0 | 0 | [2255](../../src/product-catalog/data/dct4/2255-rm97/facts.yaml) `RM-97` |
| upp | UPP8M v1.x | UEMK / UEM (v4.x, v6.0) | 1 | 1 | 1 | [6310i](../../src/product-catalog/data/dct4/6310i-npl1/facts.yaml) `NPL-1` |
| upp | UPP8M v2.x / UPP8M v1.x | UEMK / UEM (v4.x, v6.0) / UEME | 1 | 0 | 1 | [616](../../src/product-catalog/data/dct4/616-rv1/facts.yaml) `RV-1` |
| upp | UPP8M v2.x / UPP8M v3.x | UEMK_EDGE / UEMK | 1 | 1 | 1 | [7200](../../src/product-catalog/data/dct4/7200-rh23/facts.yaml) `RH-23` |
| upp | UPP8M v3.x / UPP8M v4.x | UEMK_EDGE / UEMC | 1 | 1 | 1 | [3200](../../src/product-catalog/data/dct4/3200-rh30/facts.yaml) `RH-30` |
| upp | UPP8M v4.x | UEMCR | 1 | 0 | 0 | [2366i](../../src/product-catalog/data/dct4/2366i-rm155/facts.yaml) `RM-155` |
| upp | a UPP die no document read names | UEMC | 1 | 0 | 0 | [2355](../../src/product-catalog/data/dct4/2355-rm121/facts.yaml) `RM-121` |
| upp + da250 | UPP8M v2.x | UEMK | 1 | 1 | 1 | [3300](../../src/product-catalog/data/dct4/3300-nem1/facts.yaml) `NEM-1` |
| upp + da250 | UPP8M v3.x | UEMK | 1 | 1 | 1 | [3300b](../../src/product-catalog/data/dct4/3300b-nem2/facts.yaml) `NEM-2` |
| upp + omap1 | UPP8M v3.x / OMAP1510 (HELEN) | UEMK_EDGE | 1 | 1 | 1 | [6620](../../src/product-catalog/data/dct4/6620-nhl12/facts.yaml) `NHL-12` |
| upp + omap1 | UPP8M v3.x / UPP8M v4.x / OMAP1510 (HELEN) | UEMK_EDGE | 1 | 1 | 1 | [7710](../../src/product-catalog/data/dct4/7710-rm12/facts.yaml) `RM-12` |
| upp + omap1 | UPP8M v4.x / OMAP1510 (HELEN) / StUF (stacked UPP + flash) | UEMEK | 1 | 1 | 1 | [9300i](../../src/product-catalog/data/dct4/9300i-ra8/facts.yaml) `RA-8` |
| wd2 | UPP_WD2 v2.x | UEM (v4.x, v6.0) / AEM | 1 | 1 | 1 | [7650](../../src/product-catalog/data/dct4/7650-nhl2na/facts.yaml) `NHL-2NA` |
| wd2 | UPP_WD2 v2.x | UEMK | 1 | 1 | 1 | [3600](../../src/product-catalog/data/dct4/3600-nhm10/facts.yaml) `NHM-10` |
| wd2 | [U] | [U] | 1 | 0 | 1 | [Remote Camera](../../src/product-catalog/data/dct4/remote-camera-pt6/facts.yaml) `PT-6` |
| wd2 + da250 | UPP_WD2 v2.x | UEMK | 1 | 1 | 1 | [N-Gage](../../src/product-catalog/data/dct4/n-gage-nem4/facts.yaml) `NEM-4` |

#### Cores and DSPs

Every combination of core, by what the code does, and DSP arrangement. 17 distinct.

| Nodes | Core | DSP | Product types | In scope | With builds read | Example |
|---|---|---|---:|---:|---:|---|
| upp | ARM7TDMI, big-endian, no MMU | one Lead3 DSP, its program inside the MCU image | 100 | 100 | 100 | [1100](../../src/product-catalog/data/dct4/1100-rh18/facts.yaml) `RH-18` |
| upp | [U] | [U] | 38 | 11 | 1 | [6340i](../../src/product-catalog/data/dct4/6340i-rh13/facts.yaml) `RH-13` |
| upp | the core of the UPP builds that set up an MMU | one Lead3 DSP, its program inside the MCU image | 15 | 10 | 15 | [30](../../src/product-catalog/data/dct4/30-tme3/facts.yaml) `TME-3` |
| tiku | TI925T (ARM925T, ARMv4T) | two Lead3 DSPs (A-DSP and C-DSP), both programs inside the MCU image | 14 | 14 | 14 | [6170](../../src/product-catalog/data/dct4/6170-rm47/facts.yaml) `RM-47` |
| tiku | [U] | [U] | 9 | 0 | 0 | [2865](../../src/product-catalog/data/dct4/2865-rm193/facts.yaml) `RM-193` |
| upp | the core of the UPP builds that set up an MMU | a DSP head of count 0x00B7 (the CDMA builds) | 9 | 0 | 9 | [1220](../../src/product-catalog/data/dct4/1220-nkc1/facts.yaml) `NKC-1` |
| wd2 | the ARM9-class core of the later WD2 cores (part number 0x926 tested) | one Lead3 DSP, its program in the core's enciphered window | 8 | 7 | 8 | [3230](../../src/product-catalog/data/dct4/3230-rm51/facts.yaml) `RM-51` |
| upp + omap1 | ARM7TDMI, big-endian, no MMU / TI925T (ARM925T, ARMv4T) | one Lead3 DSP, its program inside the MCU image / the OMAP1510's DSP (APE) | 6 | 6 | 6 | [6620](../../src/product-catalog/data/dct4/6620-nhl12/facts.yaml) `NHL-12` |
| tiku | TI925T (ARM925T, ARMv4T) | two DSP programs, both with the C-DSP head | 5 | 5 | 5 | [6111](../../src/product-catalog/data/dct4/6111-rm82/facts.yaml) `RM-82` |
| wd2 | the ARM9-class core of the first WD2 cores | one Lead3 DSP, its program in the core's enciphered window | 5 | 5 | 5 | [3600](../../src/product-catalog/data/dct4/3600-nhm10/facts.yaml) `NHM-10` |
| upp | ARM7TDMI, big-endian, no MMU | one Lead3 DSP, its program inside the MCU image / the late Series 30 DSP head (count 0x00FF) | 4 | 4 | 4 | [2300](../../src/product-catalog/data/dct4/2300-rm4/facts.yaml) `RM-4` |
| upp | ARM7TDMI, big-endian, no MMU | a DSP head of count 0x006B (TDMA builds) | 3 | 0 | 3 | [3520](../../src/product-catalog/data/dct4/3520-rh21/facts.yaml) `RH-21` |
| upp | the core of the UPP builds that set up an MMU | a DSP head of count 0x006C (TDMA builds) | 2 | 0 | 2 | [6340](../../src/product-catalog/data/dct4/6340-npm2nx/facts.yaml) `NPM-2NX` |
| upp + da250 | ARM7TDMI, big-endian, no MMU | one Lead3 DSP, its program inside the MCU image / TMS320DA250 auxiliary DSP | 2 | 2 | 2 | [3300](../../src/product-catalog/data/dct4/3300-nem1/facts.yaml) `NEM-1` |
| [U] | [U] | [U] | 1 | 0 | 1 | [D211](../../src/product-catalog/data/dct4/d211-dte1/facts.yaml) `DTE-1` |
| upp + omap1 | TI925T (ARM925T, ARMv4T) | the OMAP1510's DSP (APE) | 1 | 1 | 0 | [9500b](../../src/product-catalog/data/dct4/9500b-ra3/facts.yaml) `RA-3` |
| wd2 + da250 | the ARM9-class core of the first WD2 cores | one Lead3 DSP, its program in the core's enciphered window / TMS320DA250 auxiliary DSP | 1 | 1 | 1 | [N-Gage](../../src/product-catalog/data/dct4/n-gage-nem4/facts.yaml) `NEM-4` |

#### Memory and media

Every combination of flash and RAM arrangement and memory card. 33 distinct.

| Flash, RAM, mass memory | Card | Product types | In scope | With builds read | Example |
|---|---|---:|---:|---:|---|
| 64 Mbit NOR | [U] | 32 | 11 | 20 | [610](../../src/product-catalog/data/dct4/610-tfe4/facts.yaml) `TFE-4` |
| 256 Mbit NOR + 32 Mbit PSRAM combo | [U] | 23 | 23 | 17 | [1680 classic](../../src/product-catalog/data/dct4/1680-classic-rm394/facts.yaml) `RM-394` |
| 32 Mbit NOR | [U] | 23 | 16 | 18 | [30](../../src/product-catalog/data/dct4/30-tme3/facts.yaml) `TME-3` |
| [U] | [U] | 19 | 15 | 17 | [1101](../../src/product-catalog/data/dct4/1101-rh75/facts.yaml) `RH-75` |
| 128 Mbit NOR + 16 Mbit PSRAM combo | [U] | 17 | 16 | 16 | [1600b](../../src/product-catalog/data/dct4/1600b-rh65/facts.yaml) `RH-65` |
| 128 Mbit NOR + 16 Mbit UtRAM combo | [U] | 12 | 10 | 10 | [3220](../../src/product-catalog/data/dct4/3220-rh37/facts.yaml) `RH-37` |
| 128 Mbit NOR | [U] | 11 | 11 | 10 | [2680 slide](../../src/product-catalog/data/dct4/2680-slide-rm392/facts.yaml) `RM-392` |
| 16 Mbit NOR | [U] | 11 | 5 | 11 | [1100](../../src/product-catalog/data/dct4/1100-rh18/facts.yaml) `RH-18` |
| 64 Mbit NOR + 4 Mbit SRAM combo | [U] | 11 | 10 | 10 | [3100](../../src/product-catalog/data/dct4/3100-rh19/facts.yaml) `RH-19` |
| 128 Mbit NOR / SDRAM | MMC / RS-MMC card | 9 | 9 | 9 | [3230](../../src/product-catalog/data/dct4/3230-rm51/facts.yaml) `RM-51` |
| 128 Mbit NOR + 8 Mbit SRAM combo | [U] | 8 | 6 | 6 | [6108](../../src/product-catalog/data/dct4/6108-rh4/facts.yaml) `RH-4` |
| 128 Mbit NOR / SDRAM / NAND flash | [U] | 7 | 7 | 7 | [6111](../../src/product-catalog/data/dct4/6111-rm82/facts.yaml) `RM-82` |
| 128 Mbit NOR / SDRAM / NAND flash | MMC / RS-MMC card | 5 | 4 | 4 | [6170](../../src/product-catalog/data/dct4/6170-rm47/facts.yaml) `RM-47` |
| 256 Mbit NOR / SDRAM | [U] | 4 | 0 | 0 | [2865](../../src/product-catalog/data/dct4/2865-rm193/facts.yaml) `RM-193` |
| 64 Mbit NOR / SDRAM | MMC / RS-MMC card | 4 | 4 | 4 | [3600](../../src/product-catalog/data/dct4/3600-nhm10/facts.yaml) `NHM-10` |
| 32 Mbit NOR / SDRAM / NAND flash / DiskOnChip (MDOC) | MMC / RS-MMC card | 3 | 3 | 2 | [7710](../../src/product-catalog/data/dct4/7710-rm12/facts.yaml) `RM-12` |
| 64 Mbit NOR / SDRAM / NAND flash / DiskOnChip (MDOC) | MMC / RS-MMC card | 3 | 3 | 3 | [9300](../../src/product-catalog/data/dct4/9300-rae6/facts.yaml) `RAE-6` |
| 128 Mbit NOR + 8 Mbit SRAM combo / 128 Mbit NOR + 16 Mbit UtRAM combo | [U] | 2 | 2 | 2 | [7250](../../src/product-catalog/data/dct4/7250-nhl4j/facts.yaml) `NHL-4J` |
| 256 Mbit NOR | [U] | 2 | 2 | 1 | [2330 classic](../../src/product-catalog/data/dct4/2330-classic-rm512/facts.yaml) `RM-512` |
| 32 Mbit NOR / SDRAM / NAND flash | MMC / RS-MMC card | 2 | 2 | 2 | [6620](../../src/product-catalog/data/dct4/6620-nhl12/facts.yaml) `NHL-12` |
| 64 Mbit NOR | R-UIM | 2 | 0 | 0 | [2270](../../src/product-catalog/data/dct4/2270-rh3p/facts.yaml) `RH-3P` |
| 64 Mbit NOR + 16 Mbit PSRAM combo | [U] | 2 | 1 | 1 | [6030b](../../src/product-catalog/data/dct4/6030b-rm225/facts.yaml) `RM-225` |
| 128 Mbit NOR | MMC / RS-MMC card | 1 | 1 | 1 | [3300](../../src/product-catalog/data/dct4/3300-nem1/facts.yaml) `NEM-1` |
| 128 Mbit NOR + 16 Mbit UtRAM combo | R-UIM | 1 | 0 | 0 | [6225](../../src/product-catalog/data/dct4/6225-rh27/facts.yaml) `RH-27` |
| 128 Mbit NOR + 8 Mbit SRAM combo | MMC / RS-MMC card | 1 | 1 | 1 | [3300b](../../src/product-catalog/data/dct4/3300b-nem2/facts.yaml) `NEM-2` |
| 128 Mbit NOR / SDRAM / NAND flash | MMC / RS-MMC card / miniSD / microSD card / R-UIM | 1 | 0 | 0 | [6275](../../src/product-catalog/data/dct4/6275-rm154/facts.yaml) `RM-154` |
| 128 Mbit NOR / SDRAM / NAND flash | miniSD / microSD card | 1 | 0 | 0 | [6265](../../src/product-catalog/data/dct4/6265-rm66/facts.yaml) `RM-66` |
| 64 Mbit NOR + 16 Mbit UtRAM combo | R-UIM | 1 | 0 | 0 | [2125](../../src/product-catalog/data/dct4/2125-rh71/facts.yaml) `RH-71` |
| 64 Mbit NOR + 16 Mbit UtRAM combo | [U] | 1 | 1 | 1 | [2650](../../src/product-catalog/data/dct4/2650-rh53/facts.yaml) `RH-53` |
| 64 Mbit NOR / SDRAM | [U] | 1 | 1 | 1 | [6650](../../src/product-catalog/data/dct4/6650-nhm1/facts.yaml) `NHM-1` |
| 64 Mbit NOR / SRAM | [U] | 1 | 1 | 1 | [5100](../../src/product-catalog/data/dct4/5100-npm6/facts.yaml) `NPM-6` |
| SDRAM / NAND flash | MMC / RS-MMC card | 1 | 1 | 1 | [6230b](../../src/product-catalog/data/dct4/6230b-rh28/facts.yaml) `RH-28` |
| [U] | R-UIM | 1 | 0 | 0 | [2355](../../src/product-catalog/data/dct4/2355-rm121/facts.yaml) `RM-121` |

#### Links between processors

The product types with more than one processor node, by the link between the nodes. 3 distinct.

| Nodes | Link | Product types | In scope | With builds read | Example |
|---|---|---:|---:|---:|---|
| upp + omap1 | XBUS and XABUS (UPP to OMAP1510) | 7 | 7 | 6 | [6620](../../src/product-catalog/data/dct4/6620-nhl12/facts.yaml) `NHL-12` |
| upp + da250 | MADI to the auxiliary music DSP | 2 | 2 | 2 | [3300](../../src/product-catalog/data/dct4/3300-nem1/facts.yaml) `NEM-1` |
| wd2 + da250 | MADI to the auxiliary music DSP | 1 | 1 | 1 | [N-Gage](../../src/product-catalog/data/dct4/n-gage-nem4/facts.yaml) `NEM-4` |

### `bb5/` (204 product types)

#### Processor nodes

Every arrangement of processor nodes: the cellular node, then an application or auxiliary node. 5 distinct.

| Nodes | Product types | In scope | With builds read | Example |
|---|---:|---:|---:|---|
| rap | 162 | 162 | 153 | [2690](../../src/product-catalog/data/bb5/2690-rm635/facts.yaml) `RM-635` |
| rap + omap1 | 24 | 24 | 24 | [6630](../../src/product-catalog/data/bb5/6630-rm1/facts.yaml) `RM-1` |
| rap + omap2 | 11 | 11 | 11 | [E90](../../src/product-catalog/data/bb5/e90-ra6/facts.yaml) `RA-6` |
| juno | 5 | 0 | 5 | [2710 Navigation Edition](../../src/product-catalog/data/bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586` |
| rap + nomadik | 2 | 2 | 2 | [N96](../../src/product-catalog/data/bb5/n96-rm247/facts.yaml) `RM-247` |

#### Boards: nodes, main ASICs and PMICs

Every combination of processor nodes, main ASIC or application processor, and PMIC. 25 distinct.

| Nodes | Main ASIC, application processor | PMIC | Product types | In scope | With builds read | Example |
|---|---|---|---:|---:|---:|---|
| rap | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | 36 | 36 | 35 | [5230](../../src/product-catalog/data/bb5/5230-rm588/facts.yaml) `RM-588` |
| rap | RAPGSM v1.1 | Retu / Tahvo | 30 | 30 | 30 | [3109 classic](../../src/product-catalog/data/bb5/3109-classic-rm274/facts.yaml) `RM-274` |
| rap | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | 19 | 19 | 17 | [3120 classic](../../src/product-catalog/data/bb5/3120-classic-rm364/facts.yaml) `RM-364` |
| rap | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | 17 | 17 | 17 | [2690](../../src/product-catalog/data/bb5/2690-rm635/facts.yaml) `RM-635` |
| rap + omap1 | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | 14 | 14 | 14 | [6630](../../src/product-catalog/data/bb5/6630-rm1/facts.yaml) `RM-1` |
| rap | RAPUYAMA v1.1x | Gazoo | 11 | 11 | 11 | [5630 XpressMusic](../../src/product-catalog/data/bb5/5630-xpressmusic-rm431/facts.yaml) `RM-431` |
| rap | RAPUYAMA v1.1x | Gazoo / Pearl | 11 | 11 | 5 | [E52](../../src/product-catalog/data/bb5/e52-rm469/facts.yaml) `RM-469` |
| rap | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | 9 | 9 | 9 | [5530 XpressMusic](../../src/product-catalog/data/bb5/5530-xpressmusic-rm504/facts.yaml) `RM-504` |
| rap + omap1 | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | 9 | 9 | 9 | [E61](../../src/product-catalog/data/bb5/e61-rm89/facts.yaml) `RM-89` |
| rap + omap2 | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | 7 | 7 | 7 | [E90](../../src/product-catalog/data/bb5/e90-ra6/facts.yaml) `RA-6` |
| rap | RAPUYAMA v1.1x | Pearl | 6 | 6 | 6 | [6260 slide](../../src/product-catalog/data/bb5/6260-slide-rm368/facts.yaml) `RM-368` |
| juno | Juno (Broadcom BCM21351) | Loviisa (Broadcom BCM59036) | 5 | 0 | 5 | [2710 Navigation Edition](../../src/product-catalog/data/bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586` |
| rap | RAPS2 / RAP3GS2 v4 | Gazoo / Pearl | 5 | 5 | 5 | [3710 fold](../../src/product-catalog/data/bb5/3710-fold-rm509/facts.yaml) `RM-509` |
| rap | RAP3G v3.0 | Retu / Tahvo | 3 | 3 | 3 | [6151](../../src/product-catalog/data/bb5/6151-rm200/facts.yaml) `RM-200` |
| rap | RAP3GS v3.02 | VILMA / AVILMA / AVILMAS / BETTY | 3 | 3 | 3 | [6600 fold](../../src/product-catalog/data/bb5/6600-fold-rm325/facts.yaml) `RM-325` |
| rap | a RAP die no document names | [U] | 3 | 3 | 3 | [5250](../../src/product-catalog/data/bb5/5250-rm684/facts.yaml) `RM-684` |
| rap | RAP3G v2.x / RAP3G v3.0 | Retu / Tahvo | 2 | 2 | 2 | [6280](../../src/product-catalog/data/bb5/6280-rm78/facts.yaml) `RM-78` |
| rap | RAPGSM v1.1 | VILMA / AVILMA / AVILMAS / BETTY | 2 | 2 | 2 | [7500 Prism](../../src/product-catalog/data/bb5/7500-prism-rm249/facts.yaml) `RM-249` |
| rap | RAPS2 / RAP3GS2 v4 | Gazoo | 2 | 2 | 2 | [5330 XpressMusic](../../src/product-catalog/data/bb5/5330-xpressmusic-rm615/facts.yaml) `RM-615` |
| rap | RAPS2 / RAP3GS2 v4 | Pearl | 2 | 2 | 2 | [C2-01](../../src/product-catalog/data/bb5/c2-01-rm721/facts.yaml) `RM-721` |
| rap + nomadik | RAPIDO YAWE v1.1x / Nomadik STn8815 | VILMA / AVILMA / AVILMAS / BETTY / Touareg | 2 | 2 | 2 | [N96](../../src/product-catalog/data/bb5/n96-rm247/facts.yaml) `RM-247` |
| rap + omap2 | RAP3GS v2.0 / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | 2 | 2 | 2 | [N93](../../src/product-catalog/data/bb5/n93-rm55/facts.yaml) `RM-55` |
| rap + omap2 | RAP3GS v2.0 / OMAP2420 | VILMA / AVILMA / AVILMAS / Menelaus | 2 | 2 | 2 | [N93i](../../src/product-catalog/data/bb5/n93i-rm156/facts.yaml) `RM-156` |
| rap | RAP3G v2.x | Retu / Tahvo | 1 | 1 | 1 | [6288](../../src/product-catalog/data/bb5/6288-rm268/facts.yaml) `RM-268` |
| rap + omap1 | RAPS v3.0x / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | 1 | 1 | 1 | [N73](../../src/product-catalog/data/bb5/n73-rm132/facts.yaml) `RM-132` |

#### Cores and DSPs

Every combination of core, by what the code does, and DSP arrangement. 10 distinct.

| Nodes | Core | DSP | Product types | In scope | With builds read | Example |
|---|---|---|---:|---:|---:|---|
| rap | the ARM926 class (by the code) | the RAP's DSP, its program in a partition | 81 | 81 | 81 | [2690](../../src/product-catalog/data/bb5/2690-rm635/facts.yaml) `RM-635` |
| rap | the ARM11 class (by the code) | the RAP's DSP, its program in a partition | 47 | 47 | 47 | [5230](../../src/product-catalog/data/bb5/5230-rm588/facts.yaml) `RM-588` |
| rap + omap1 | the ARM926 class (by the code) | the RAP's DSP, its program in a partition / HELEN3's C55x DSP (APE) | 24 | 24 | 24 | [6630](../../src/product-catalog/data/bb5/6630-rm1/facts.yaml) `RM-1` |
| rap | the ARM11 class (by the code) | the RAP's DSP, its program in a partition / the LDSP partition (RAPUYAMA) | 22 | 22 | 22 | [5630 XpressMusic](../../src/product-catalog/data/bb5/5630-xpressmusic-rm431/facts.yaml) `RM-431` |
| rap | [U] | the RAP's DSP, its program in a partition | 9 | 9 | 0 | [3120 classic](../../src/product-catalog/data/bb5/3120-classic-rm366/facts.yaml) `RM-366` |
| rap + omap2 | the ARM11 class (by the code) | the RAP's DSP, its program in a partition | 7 | 7 | 7 | [E90](../../src/product-catalog/data/bb5/e90-ra6/facts.yaml) `RA-6` |
| juno | the ARM926 class (by the code) | [U] | 5 | 0 | 5 | [2710 Navigation Edition](../../src/product-catalog/data/bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586` |
| rap + omap2 | the ARM926 class (by the code) | the RAP's DSP, its program in a partition | 4 | 4 | 4 | [N93](../../src/product-catalog/data/bb5/n93-rm55/facts.yaml) `RM-55` |
| rap | a BB5 core class the code does not show | the RAP's DSP, its program in a partition | 3 | 3 | 3 | [E50](../../src/product-catalog/data/bb5/e50-rm170/facts.yaml) `RM-170` |
| rap + nomadik | the ARM11 class (by the code) | the RAP's DSP, its program in a partition | 2 | 2 | 2 | [N96](../../src/product-catalog/data/bb5/n96-rm247/facts.yaml) `RM-247` |

#### Memory and media

Every combination of flash and RAM arrangement and memory card. 33 distinct.

| Flash, RAM, mass memory | Card | Product types | In scope | With builds read | Example |
|---|---|---:|---:|---:|---|
| DDR SDRAM / MuxOneNAND ('M3') | miniSD / microSD card | 60 | 56 | 58 | [2710 Navigation Edition](../../src/product-catalog/data/bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586` |
| burst NOR on the cellular engine / DDR SDRAM | miniSD / microSD card | 55 | 55 | 53 | [2690](../../src/product-catalog/data/bb5/2690-rm635/facts.yaml) `RM-635` |
| SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM | MMC / RS-MMC card | 8 | 8 | 8 | [6630](../../src/product-catalog/data/bb5/6630-rm1/facts.yaml) `RM-1` |
| SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | miniSD / microSD card | 7 | 7 | 7 | [E62](../../src/product-catalog/data/bb5/e62-rm88/facts.yaml) `RM-88` |
| burst NOR on the cellular engine | [U] | 7 | 7 | 7 | [2730 classic](../../src/product-catalog/data/bb5/2730-classic-rm579/facts.yaml) `RM-579` |
| burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | miniSD / microSD card | 7 | 7 | 7 | [6120 classic](../../src/product-catalog/data/bb5/6120-classic-rm243/facts.yaml) `RM-243` |
| NAND flash / burst NOR on the cellular engine | [U] | 5 | 5 | 5 | [6682](../../src/product-catalog/data/bb5/6682-rm58/facts.yaml) `RM-58` |
| NAND flash / burst NOR on the cellular engine / DDR SDRAM | miniSD / microSD card | 5 | 5 | 5 | [E61](../../src/product-catalog/data/bb5/e61-rm89/facts.yaml) `RM-89` |
| SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM | miniSD / microSD card | 5 | 5 | 5 | [E70](../../src/product-catalog/data/bb5/e70-rm10/facts.yaml) `RM-10` |
| SDRAM / burst NOR on the cellular engine | miniSD / microSD card | 5 | 5 | 5 | [6151](../../src/product-catalog/data/bb5/6151-rm200/facts.yaml) `RM-200` |
| NAND flash / DDR SDRAM / MuxOneNAND ('M3') | miniSD / microSD card | 4 | 3 | 4 | [C3-00](../../src/product-catalog/data/bb5/c3-00-rm614/facts.yaml) `RM-614` |
| MuxOneNAND ('M3') | [U] | 3 | 3 | 3 | [C3-01](../../src/product-catalog/data/bb5/c3-01-rm776/facts.yaml) `RM-776` |
| SDRAM / DDR SDRAM / MuxOneNAND ('M3') | miniSD / microSD card | 3 | 3 | 2 | [N78](../../src/product-catalog/data/bb5/n78-rm235/facts.yaml) `RM-235` |
| SDRAM / DDR SDRAM / MuxOneNAND ('M3') / eMMC | miniSD / microSD card | 3 | 3 | 0 | [C7-00](../../src/product-catalog/data/bb5/c7-00-rm675/facts.yaml) `RM-675` |
| burst NOR on the cellular engine / DDR SDRAM / eMMC | [U] | 3 | 3 | 3 | [6500 classic](../../src/product-catalog/data/bb5/6500-classic-rm265/facts.yaml) `RM-265` |
| DDR SDRAM / MuxOneNAND ('M3') / eMMC | [U] | 2 | 2 | 2 | [X6-00](../../src/product-catalog/data/bb5/x6-00-rm551/facts.yaml) `RM-551` |
| DDR SDRAM / MuxOneNAND ('M3') / eMMC | miniSD / microSD card | 2 | 2 | 2 | [N97 mini](../../src/product-catalog/data/bb5/n97-mini-rm553/facts.yaml) `RM-553` |
| MuxOneNAND ('M3') | miniSD / microSD card | 2 | 2 | 2 | [5250](../../src/product-catalog/data/bb5/5250-rm684/facts.yaml) `RM-684` |
| NAND flash / burst NOR on the cellular engine / DDR SDRAM | MMC / RS-MMC card / miniSD / microSD card | 2 | 2 | 2 | [N77](../../src/product-catalog/data/bb5/n77-rm194/facts.yaml) `RM-194` |
| NAND flash / burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | miniSD / microSD card | 2 | 2 | 2 | [N93](../../src/product-catalog/data/bb5/n93-rm55/facts.yaml) `RM-55` |
| SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / eMMC | [U] | 2 | 2 | 2 | [N95 8GB](../../src/product-catalog/data/bb5/n95-8gb-rm320/facts.yaml) `RM-320` |
| NAND flash / DDR SDRAM / MuxOneNAND ('M3') / eMMC | [U] | 1 | 1 | 1 | [N81 8GB](../../src/product-catalog/data/bb5/n81-8gb-rm179/facts.yaml) `RM-179` |
| NAND flash / DDR SDRAM / MuxOneNAND ('M3') / eMMC | miniSD / microSD card | 1 | 1 | 1 | [N97](../../src/product-catalog/data/bb5/n97-rm505/facts.yaml) `RM-505` |
| NAND flash / burst NOR on the cellular engine | miniSD / microSD card | 1 | 1 | 1 | [N93](../../src/product-catalog/data/bb5/n93-rm153/facts.yaml) `RM-153` |
| NAND flash / burst NOR on the cellular engine / DDR SDRAM / the N91's hard disk | [U] | 1 | 1 | 1 | [N91](../../src/product-catalog/data/bb5/n91-rm158/facts.yaml) `RM-158` |
| SDRAM / DDR SDRAM / MuxOneNAND ('M3') / eMMC | [U] | 1 | 1 | 0 | [E7-00](../../src/product-catalog/data/bb5/e7-00-rm626/facts.yaml) `RM-626` |
| SDRAM / NAND flash / DDR SDRAM / MuxOneNAND ('M3') / eMMC | miniSD / microSD card | 1 | 1 | 1 | [N86 8MP](../../src/product-catalog/data/bb5/n86-8mp-rm484/facts.yaml) `RM-484` |
| SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM | [U] | 1 | 1 | 1 | [8600 Luna](../../src/product-catalog/data/bb5/8600-luna-rm164/facts.yaml) `RM-164` |
| SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / eMMC | miniSD / microSD card | 1 | 1 | 1 | [N96](../../src/product-catalog/data/bb5/n96-rm247/facts.yaml) `RM-247` |
| SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / the N91's hard disk | [U] | 1 | 1 | 1 | [N91](../../src/product-catalog/data/bb5/n91-rm43/facts.yaml) `RM-43` |
| SDRAM / burst NOR on the cellular engine | [U] | 1 | 1 | 1 | [7370](../../src/product-catalog/data/bb5/7370-rm70/facts.yaml) `RM-70` |
| SDRAM / burst NOR on the cellular engine / DDR SDRAM | miniSD / microSD card | 1 | 1 | 1 | [7390](../../src/product-catalog/data/bb5/7390-rm140/facts.yaml) `RM-140` |
| burst NOR on the cellular engine | miniSD / microSD card | 1 | 1 | 1 | [2700 classic](../../src/product-catalog/data/bb5/2700-classic-rm561/facts.yaml) `RM-561` |

#### Links between processors

The product types with more than one processor node, by the link between the nodes. 6 distinct.

| Nodes | Link | Product types | In scope | With builds read | Example |
|---|---|---:|---:|---:|---|
| rap + omap1 | the BB5 CMT to APE link (eight wires) | 15 | 15 | 15 | [6630](../../src/product-catalog/data/bb5/6630-rm1/facts.yaml) `RM-1` |
| rap + omap1 | [U] | 9 | 9 | 9 | [6682](../../src/product-catalog/data/bb5/6682-rm58/facts.yaml) `RM-58` |
| rap + omap2 | the BB5 CMT to APE link (eight wires) | 9 | 9 | 9 | [E90](../../src/product-catalog/data/bb5/e90-ra6/facts.yaml) `RA-6` |
| rap + omap2 | [U] | 2 | 2 | 2 | [N93](../../src/product-catalog/data/bb5/n93-rm153/facts.yaml) `RM-153` |
| rap + nomadik | [U] | 1 | 1 | 1 | [N96](../../src/product-catalog/data/bb5/n96-rm472/facts.yaml) `RM-472` |
| rap + nomadik | the BB5 CMT to APE link (eight wires) | 1 | 1 | 1 | [N96](../../src/product-catalog/data/bb5/n96-rm247/facts.yaml) `RM-247` |

<!-- @generated end coverage-classes -->

## The work

### What each product type costs

The tables give the classes by family, then the product types in scope that need data alone or part models.

<!-- @generated begin coverage-cost: `cargo xtask gen emulation` -->
| Family | D: data only | P: data and part models | R: a block revision | N: a node crate or a core variant | F: a family | In scope | of which a floor (`+`) | Out of scope |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `dct3` `mad` | 0 | 0 | 0 | 0 | 30 | 30 | 2 | 10 |
| `dct4` `upp` | 28 | 39 | 58 | 9 | 0 | 134 | 24 | 46 |
| `dct4` `wd2` | 0 | 6 | 0 | 2 | 5 | 13 | 1 | 1 |
| `dct4` `tiku` | 1 | 1 | 0 | 0 | 17 | 19 | 2 | 9 |
| `dct4` `unknown` | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 |
| `bb5` `rap` | 0 | 0 | 0 | 0 | 199 | 199 | 28 | 0 |
| `bb5` `juno` | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 5 |
| **all** | 29 | 46 | 58 | 11 | 251 | 395 | 57 | 72 |

#### Data only: every item read is modelled

| Product | Type | Builds | To write | Blocked by |
|---|---|---:|---|---|
| [1600](../../src/product-catalog/data/dct4/1600-rh64/facts.yaml) | `RH-64` | 18 | nothing | — |
| [1600b](../../src/product-catalog/data/dct4/1600b-rh65/facts.yaml) | `RH-65` | 2 | nothing | — |
| [2600](../../src/product-catalog/data/dct4/2600-rh59/facts.yaml) | `RH-59` | 8 | nothing ([S] assumed: the RH-19 model) | unknown: UEM (v4.x, v6.0) |
| [2600b](../../src/product-catalog/data/dct4/2600b-rh60/facts.yaml) | `RH-60` | 3 | nothing ([S] assumed: the RH-19 model) | — |
| [3100b](../../src/product-catalog/data/dct4/3100b-rh50/facts.yaml) | `RH-50` | 4 | nothing ([S] assumed: the RH-19 model) | — |
| [3200](../../src/product-catalog/data/dct4/3200-rh31/facts.yaml) | `RH-31` | 9 | nothing | — |
| [3220](../../src/product-catalog/data/dct4/3220-rh37/facts.yaml) | `RH-37` | 15 | nothing | — |
| [3220b](../../src/product-catalog/data/dct4/3220b-rh49/facts.yaml) | `RH-49` | 15 | nothing | — |
| [5100](../../src/product-catalog/data/dct4/5100-npm6/facts.yaml) | `NPM-6` | 5 | nothing | — |
| [5100](../../src/product-catalog/data/dct4/5100-npm6u/facts.yaml) | `NPM-6U` | 2 | nothing | unknown: the core of the UPP builds that set up an MMU; unknown: a UPP die no document read names; no service document read |
| [5100](../../src/product-catalog/data/dct4/5100-npm6x/facts.yaml) | `NPM-6X` | 3 | nothing | — |
| [5140](../../src/product-catalog/data/dct4/5140-npl4/facts.yaml) | `NPL-4` | 5 | nothing | — |
| [5140](../../src/product-catalog/data/dct4/5140-npl5/facts.yaml) | `NPL-5` | 5 | nothing | — |
| [5140i](../../src/product-catalog/data/dct4/5140i-rm104/facts.yaml) | `RM-104` | 9 | nothing | — |
| [6020](../../src/product-catalog/data/dct4/6020-rm30/facts.yaml) | `RM-30` | 11 | nothing | — |
| [6020b](../../src/product-catalog/data/dct4/6020b-rm31/facts.yaml) | `RM-31` | 11 | nothing | — |
| [6021](../../src/product-catalog/data/dct4/6021-rm95/facts.yaml) | `RM-95` | 7 | nothing | unknown: a UPP die no document read names; no service document read |
| [6030](../../src/product-catalog/data/dct4/6030-rm75/facts.yaml) | `RM-75` | 4 | nothing | unknown: a UPP die no document read names; no service document read |
| [6100](../../src/product-catalog/data/dct4/6100-npl2/facts.yaml) | `NPL-2` | 7 | nothing ([S] assumed: the RH-19 model) | — |
| [6200](../../src/product-catalog/data/dct4/6200-npl3/facts.yaml) | `NPL-3` | 3 | nothing | — |
| [6220](../../src/product-catalog/data/dct4/6220-rh20/facts.yaml) | `RH-20` | 5 | nothing | — |
| [6500](../../src/product-catalog/data/dct4/6500-nhl6u/facts.yaml) | `NHL-6U` | 5 | nothing | unknown: a UPP die no document read names; no service document read |
| [6610](../../src/product-catalog/data/dct4/6610-nhl4u/facts.yaml) | `NHL-4U` | 6 | nothing | unknown: UEM (v4.x, v6.0) |
| [6610i](../../src/product-catalog/data/dct4/6610i-rm37/facts.yaml) | `RM-37` | 5 | nothing | — |
| [6822](../../src/product-catalog/data/dct4/6822-rm68/facts.yaml) | `RM-68` | 6 | nothing | unknown: a UPP die no document read names; no service document read |
| [7210](../../src/product-catalog/data/dct4/7210-nhl4/facts.yaml) | `NHL-4` | 6 | nothing | unknown: UEM (v4.x, v6.0) |
| [7250](../../src/product-catalog/data/dct4/7250-nhl4j/facts.yaml) | `NHL-4J` | 3 | nothing | — |
| [7250i](../../src/product-catalog/data/dct4/7250i-nhl4jx/facts.yaml) | `NHL-4JX` | 5 | nothing | — |
| [7280](../../src/product-catalog/data/dct4/7280-rm34/facts.yaml) | `RM-34` | 3 | nothing | no service document read |

#### Data and part models

| Product | Type | Builds | To write | Blocked by |
|---|---|---:|---|---|
| [1100](../../src/product-catalog/data/dct4/1100-rh18/facts.yaml) | `RH-18` | 11 | monochrome 96 x 65; driver lcd_om6218 ([S] assumed: Mjoelner (PMB3346, PMB3347) as the RH-19 model) | 5 of 11 builds left encrypted |
| [1100](../../src/product-catalog/data/dct4/1100-rh36/facts.yaml) | `RH-36` | 6 | monochrome 96 x 65; driver lcd_om6218 ([S] assumed: Mjoelner (PMB3346, PMB3347) as the RH-19 model) | 3 of 6 builds left encrypted |
| [1100](../../src/product-catalog/data/dct4/1100-rh38/facts.yaml) | `RH-38` | 7 | monochrome 96 x 65; driver lcd_om6218 ([S] assumed: Mjoelner (PMB3346, PMB3347) as the RH-19 model) | 2 of 7 builds left encrypted |
| [1101](../../src/product-catalog/data/dct4/1101-rh75/facts.yaml) | `RH-75` | 2 | monochrome 96 x 65; driver lcd_om6218 | unknown: a UPP die no document read names |
| [1110](../../src/product-catalog/data/dct4/1110-rh69/facts.yaml) | `RH-69` | 0 | monochrome 96 x 68 | no firmware in the library |
| [1110](../../src/product-catalog/data/dct4/1110-rh70/facts.yaml) | `RH-70` | 10 | monochrome 96 x 68 | — |
| [1112](../../src/product-catalog/data/dct4/1112-rh92/facts.yaml) | `RH-92` | 5 | monochrome 96 x 68 | — |
| [1112](../../src/product-catalog/data/dct4/1112-rh93/facts.yaml) | `RH-93` | 11 | monochrome 96 x 68 | — |
| [1202](../../src/product-catalog/data/dct4/1202-rh112/facts.yaml) | `RH-112` | 4 | monochrome 96 x 68 | unknown: the die behind ASIC id 2293 |
| [1661](../../src/product-catalog/data/dct4/1661-rh121/facts.yaml) | `RH-121` | 2 | colour 128 x 160 (132 x 162 glass) | unknown: the die behind ASIC id 2293; no service document read |
| [1662](../../src/product-catalog/data/dct4/1662-rh122/facts.yaml) | `RH-122` | 4 | colour 128 x 160 (132 x 162 glass) | unknown: the die behind ASIC id 2293; no service document read |
| [2300](../../src/product-catalog/data/dct4/2300-rm4/facts.yaml) | `RM-4` | 9 | monochrome 96 x 65; TEA5777 AM/FM receiver ([S] assumed: Mjoelner (PMB3346, PMB3347) as the RH-19 model) | 3 of 9 builds left encrypted |
| [2300](../../src/product-catalog/data/dct4/2300-rm5/facts.yaml) | `RM-5` | 7 | monochrome 96 x 65; TEA5777 AM/FM receiver ([S] assumed: Mjoelner (PMB3346, PMB3347) as the RH-19 model) | 2 of 7 builds left encrypted |
| [2310](../../src/product-catalog/data/dct4/2310-rm189/facts.yaml) | `RM-189` | 10 | TEA5761 / TEA5760 FM receiver | — |
| [2650](../../src/product-catalog/data/dct4/2650-rh53/facts.yaml) | `RH-53` | 7 | UEMC ([S] assumed: Mjoelner (PMB3346, PMB3347) as the RH-19 model) | — |
| [2651](../../src/product-catalog/data/dct4/2651-rh54/facts.yaml) | `RH-54` | 2 | UEMC ([S] assumed: Mjoelner (PMB3346, PMB3347) as the RH-19 model) | — |
| [2680 slide](../../src/product-catalog/data/dct4/2680-slide-rm500/facts.yaml) | `RM-500` | 1 | colour 128 x 160 (132 x 162 glass) | unknown: a UPP die no document read names; no service document read |
| [3100](../../src/product-catalog/data/dct4/3100-rh19/facts.yaml) | `RH-19` | 10 | UEMC | — |
| [3108](../../src/product-catalog/data/dct4/3108-rh6/facts.yaml) | `RH-6` | 3 | TSC2046 touch controller ([S] assumed: Mjoelner (PMB3346, PMB3347) as the RH-19 model) | — |
| [3200](../../src/product-catalog/data/dct4/3200-rh30/facts.yaml) | `RH-30` | 9 | UEMC | — |
| [3510i](../../src/product-catalog/data/dct4/3510i-rh9/facts.yaml) | `RH-9` | 9 | colour 96 x 65; driver lcd_color_lds171 ([S] assumed: Mjoelner (PMB3346, PMB3347) as the RH-19 model) | — |
| [3595](../../src/product-catalog/data/dct4/3595-npm10/facts.yaml) | `NPM-10` | 3 | colour 96 x 65; driver lcd_color_lds171 ([S] assumed: Mjoelner (PMB3346, PMB3347) as the RH-19 model) | — |
| [5030](../../src/product-catalog/data/dct4/5030-rm524/facts.yaml) | `RM-524` | 2 | colour 128 x 160 (132 x 162 glass) | unknown: the die behind ASIC id 2293 |
| [6021](../../src/product-catalog/data/dct4/6021-rm94/facts.yaml) | `RM-94` | 7 | BT202 module (BlueCore3 ROM); TEA5761 / TEA5760 FM receiver | — |
| [6101](../../src/product-catalog/data/dct4/6101-rm76/facts.yaml) | `RM-76` | 10 | colour 128 x 160 (132 x 162 glass); a second display; BlueCore4 ROM; TEA5761 / TEA5760 FM receiver | — |
| [6101b](../../src/product-catalog/data/dct4/6101b-rm77/facts.yaml) | `RM-77` | 10 | colour 128 x 160 (132 x 162 glass); a second display; TEA5761 / TEA5760 FM receiver | — |
| [6102i](../../src/product-catalog/data/dct4/6102i-rm162/facts.yaml) | `RM-162` | 5 | colour 128 x 160 (132 x 162 glass); BlueCore4 ROM; TEA5761 / TEA5760 FM receiver | — |
| [6103](../../src/product-catalog/data/dct4/6103-rm161/facts.yaml) | `RM-161` | 5 | colour 128 x 160 (132 x 162 glass); a second display; BlueCore4 ROM; TEA5761 / TEA5760 FM receiver | — |
| [6108](../../src/product-catalog/data/dct4/6108-rh4/facts.yaml) | `RH-4` | 4 | TSC2046 touch controller ([S] assumed: Mjoelner (PMB3346, PMB3347) as the RH-19 model) | — |
| [6800](../../src/product-catalog/data/dct4/6800-nhl6/facts.yaml) | `NHL-6` | 2 | HAGAR 5; the fold-out keyboard's flip microcontroller | — |
| [6800a](../../src/product-catalog/data/dct4/6800a-nsb9/facts.yaml) | `NSB-9` | 3 | HAGAR 5; the fold-out keyboard's flip microcontroller | — |
| [6810](../../src/product-catalog/data/dct4/6810-rm2/facts.yaml) | `RM-2` | 5 | HONI56F (Honi); BT102 module (BlueCore2); BT202 module (BlueCore3 ROM) | — |
| [6820](../../src/product-catalog/data/dct4/6820-nhl9/facts.yaml) | `NHL-9` | 13 | BT102 module (BlueCore2); BT202 module (BlueCore3 ROM); the fold-out keyboard's flip microcontroller | — |
| [6820](../../src/product-catalog/data/dct4/6820-rh26/facts.yaml) | `RH-26` | 13 | BT102 module (BlueCore2); the fold-out keyboard's flip microcontroller | — |
| [6822](../../src/product-catalog/data/dct4/6822-rm69/facts.yaml) | `RM-69` | 6 | UEMC; BT102 module (BlueCore2); the fold-out keyboard's flip microcontroller | — |
| [7200](../../src/product-catalog/data/dct4/7200-rh23/facts.yaml) | `RH-23` | 4 | a second display; driver lcd_color_siriustwin | — |
| [7260](../../src/product-catalog/data/dct4/7260-rm17/facts.yaml) | `RM-17` | 7 | TEA5761 / TEA5760 FM receiver | — |
| [7360](../../src/product-catalog/data/dct4/7360-rm127/facts.yaml) | `RM-127` | 4 | colour 128 x 160 (132 x 162 glass); TEA5761 / TEA5760 FM receiver | — |
| [8910i](../../src/product-catalog/data/dct4/8910i-nhm4nx/facts.yaml) | `NHM-4NX` | 4 | HAGAR 5; colour 96 x 65; driver lcd_color_lds171; BT102 module (BlueCore2) | unknown: UEM (v4.x, v6.0) |
| [3230](../../src/product-catalog/data/dct4/3230-rm51/facts.yaml) | `RM-51` | 17 | MMC / RS-MMC card; BT102 module (BlueCore2); TJA4 Bluetooth module; ISP1182 USB device controller ([S] assumed: UPP_WD2 v3.2 as the RH-51 model; colour 176 x 208 as the RH-51 model) | — |
| [6260](../../src/product-catalog/data/dct4/6260-rm25/facts.yaml) | `RM-25` | 9 | MMC / RS-MMC card; BT102 module (BlueCore2); TJA4 Bluetooth module; ISP1182 USB device controller ([S] assumed: UPP_WD2 v3.2 as the RH-51 model; colour 176 x 208 as the RH-51 model) | — |
| [6670](../../src/product-catalog/data/dct4/6670-rh67/facts.yaml) | `RH-67` | 8 | MMC / RS-MMC card; BT202 module (BlueCore3 ROM); TJA4 Bluetooth module; ISP1182 USB device controller ([S] assumed: UPP_WD2 v3.2 as the RH-51 model; colour 176 x 208 as the RH-51 model) | — |
| [6670b](../../src/product-catalog/data/dct4/6670b-rh68/facts.yaml) | `RH-68` | 5 | MMC / RS-MMC card; BT202 module (BlueCore3 ROM); TJA4 Bluetooth module; ISP1182 USB device controller ([S] assumed: UPP_WD2 v3.2 as the RH-51 model; colour 176 x 208 as the RH-51 model) | — |
| [7610](../../src/product-catalog/data/dct4/7610-rh51/facts.yaml) | `RH-51` | 18 | MMC / RS-MMC card; BT102 module (BlueCore2); BT202 module (BlueCore3 ROM); TJA4 Bluetooth module; ISP1182 USB device controller | — |
| [7610b](../../src/product-catalog/data/dct4/7610b-rh52/facts.yaml) | `RH-52` | 3 | MMC / RS-MMC card; BT102 module (BlueCore2); BT202 module (BlueCore3 ROM); TJA4 Bluetooth module; ISP1182 USB device controller ([S] assumed: UPP_WD2 v3.2 as the RH-51 model; colour 176 x 208 as the RH-51 model) | — |
| [7280](../../src/product-catalog/data/dct4/7280-rm14/facts.yaml) | `RM-14` | 3 | a Helgo the documents do not version; colour 208 x 104; BT102 module (BlueCore2); TJA4 Bluetooth module; TEA5761 / TEA5760 FM receiver | — |

<!-- @generated end coverage-cost -->

### What to write, by what it unlocks

Each generation has two tables. The first ranks everything still to write by the product types in scope that need it.
*Completes alone* counts those for which it is the only thing missing.

The second is an order. Each step writes the one thing that completes the most product types, counting only those
whose builds [the census](../../src/product-catalog/data/README.md#where-the-facts-come-from) read. The order ranks by
product types completed and knows nothing of effort.

<!-- @generated begin coverage-unlocks: `cargo xtask gen emulation` -->

#### `dct3/`

| To write | Class | Product types in scope that need it | of which with builds read | Completes alone | Where it lands |
|---|---|---:|---:|---:|---|
| the MAD's C54x DSP: mask ROM and an uploaded run | F | 30 | 30 | 0 | the slot mad.dsp of ngfxe-node-mad, three implementations: Null; a whole-DSP stand-in at the mailbox (necessary HLE: a crate ngfxe-dsp-hle-&lt;the MAD's interface>, once the interface has its measured name); its own code on ngfxe-isa-c54x and ngfxe-cpu-c54x from the person's dump of the mask ROM, which no package holds (design:architecture) |
| the MAD family | F | 30 | 30 | 0 | ngfxe-products-mad, ngfxe-node-mad, ngfxe-ip-mad (design:architecture): designed, and built at the family's start, last in the order of the generations (scope:order); the code holds the family's slug (FamilySlug::Mad) and its SoC line's vocabulary (SocKind::Mad) |
| CCONT | P | 28 | 28 | 0 | ngfxe-pmic-ccont: CCONT alone, on the MAD's serial bus beside the display (design:architecture; at the family's start) |
| COBBA | P | 28 | 28 | 0 | ngfxe-part-audio::cobba: the audio codec and the radio's converters, one chip beside the PMIC (the parallel COBBA_GJ, the serial COBBA_GJP) (design:architecture; at the family's start) |
| monochrome 84 x 48 | P | 23 | 23 | 0 | ngfxe-part-display, the remaining controllers sized from their panel facts (design:displays) |
| HAGAR 5 | P | 16 | 16 | 0 | ngfxe-part-rf::hagar: earlier revisions with their register evidence, and the DCT-3 bus connection (design:architecture; design:upp-rf) |
| MAD2WD1 | F | 16 | 16 | 0 | ngfxe-node-mad: a SiliconRev row of the MAD line, a revision per block of ngfxe-ip-mad (design:architecture; at the family's start, last in the order of the generations) |
| CRFU and SUMMA / PLUSSA | P | 12 | 12 | 0 | ngfxe-part-rf, a module beside hagar over the MAD's serial bus (design:architecture; at the family's start) |
| a serial EEPROM | P | 12 | 12 | 0 | ngfxe-part-mem::eeprom, a new module; where the flash stands in for one it is a region of the NOR (design:architecture; design:media, at the family's start) |
| MAD2 (rom3, rom4) | F | 10 | 10 | 0 | ngfxe-node-mad: a SiliconRev row of the MAD line, a revision per block of ngfxe-ip-mad (design:architecture; at the family's start, last in the order of the generations) |
| monochrome 96 x 60 | P | 2 | 2 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| FBUS or a UART to a second processor (DCT-3) | N | 2 | 2 | 0 | ngfxe-links: a UART link, LinkKind::Uart with its measured name (FBUS) a field: to the 5510's mu4 peer, and to the 9110's PDA side, which is declared absent (design:architecture; design:multi-node) |
| MAD2PR1 | F | 2 | 2 | 0 | ngfxe-node-mad: a SiliconRev row of the MAD line, a revision per block of ngfxe-ip-mad (design:architecture; at the family's start, last in the order of the generations) |
| TLV320AIC23B audio codec | N | 1 | 1 | 0 | ngfxe-part-audio, on the node that carries it (ngfxe-node-omap1, ngfxe-node-da250); on the 5510 it is behind the mu4 peer and has no model (design:architecture; design:multi-node, design:aux-nodes) |
| the 9110's Elan SC450 application node | N | 1 | 1 | 0 | no crate: the node is declared absent (NodeImpl::Absent, a debt row) and the phone engine runs without it; no x86 core is reserved (design:architecture) |
| the 5510's UI module (MU4) | P | 1 | 1 | 0 | ngfxe-part-input::mu4: the module's microcontroller as a peer at FBUS that reports the keys (necessary HLE, a debt row), the DA150 silent; no node crate (design:architecture: the MSP430 a part) |

An order that completes the most product types soonest. Over the 30 product types in scope whose builds the census read (30 are in scope in all): 0 of them need nothing written today. Each step writes the one thing that completes the most product types; where no single thing completes any, the thing the most unfinished product types need.

| Step | Write | Class | Completes | Complete so far | Completed product types |
|---:|---|---|---:|---:|---|
| 1 | the MAD's C54x DSP: mask ROM and an uploaded run | F | 0 | 0 | — |
| 2 | the MAD family | F | 2 | 2 | [unknown](../../src/product-catalog/data/dct3/unknown-npb1bb/facts.yaml) `NPB-1BB`, [unknown](../../src/product-catalog/data/dct3/unknown-npb1rb/facts.yaml) `NPB-1RB` |
| 3 | CCONT | P | 0 | 2 | — |
| 4 | COBBA | P | 0 | 2 | — |
| 5 | monochrome 84 x 48 | P | 0 | 2 | — |
| 6 | HAGAR 5 | P | 0 | 2 | — |
| 7 | MAD2WD1 | F | 13 | 15 | [2100](../../src/product-catalog/data/dct3/2100-nam2/facts.yaml) `NAM-2`, [3310](../../src/product-catalog/data/dct3/3310-nhm5/facts.yaml) `NHM-5`, [3330](../../src/product-catalog/data/dct3/3330-nhm6/facts.yaml) `NHM-6`, [3350](../../src/product-catalog/data/dct3/3350-nhm9/facts.yaml) `NHM-9`, [3390](../../src/product-catalog/data/dct3/3390-npb1/facts.yaml) `NPB-1`, [3410](../../src/product-catalog/data/dct3/3410-nhm2/facts.yaml) `NHM-2` and 7 more |
| 8 | monochrome 96 x 60 | P | 2 | 17 | [6210](../../src/product-catalog/data/dct3/6210-npe3/facts.yaml) `NPE-3`, [6250](../../src/product-catalog/data/dct3/6250-nhm3/facts.yaml) `NHM-3` |
| 9 | CRFU and SUMMA / PLUSSA | P | 0 | 17 | — |
| 10 | a serial EEPROM | P | 0 | 17 | — |
| 11 | MAD2 (rom3, rom4) | F | 9 | 26 | [5110](../../src/product-catalog/data/dct3/5110-nse1/facts.yaml) `NSE-1`, [5110i](../../src/product-catalog/data/dct3/5110i-nse2/facts.yaml) `NSE-2`, [5130](../../src/product-catalog/data/dct3/5130-nsk1/facts.yaml) `NSK-1`, [5190](../../src/product-catalog/data/dct3/5190-nsb1/facts.yaml) `NSB-1`, [6110](../../src/product-catalog/data/dct3/6110-nse3/facts.yaml) `NSE-3`, [6130](../../src/product-catalog/data/dct3/6130-nsk3/facts.yaml) `NSK-3` and 3 more |
| 12 | MAD2PR1 | F | 2 | 28 | [3210](../../src/product-catalog/data/dct3/3210-nse8/facts.yaml) `NSE-8`, [7110](../../src/product-catalog/data/dct3/7110-nse5/facts.yaml) `NSE-5` |
| 13 | FBUS or a UART to a second processor (DCT-3) | N | 0 | 28 | — |
| 14 | the 9110's Elan SC450 application node | N | 1 | 29 | [9110](../../src/product-catalog/data/dct3/9110-rae2/facts.yaml) `RAE-2` |
| 15 | TLV320AIC23B audio codec | N | 0 | 29 | — |
| 16 | the 5510's UI module (MU4) | P | 1 | 30 | [5510](../../src/product-catalog/data/dct3/5510-npm5/facts.yaml) `NPM-5` |


#### `dct4/`

| To write | Class | Product types in scope that need it | of which with builds read | Completes alone | Where it lands |
|---|---|---:|---:|---:|---|
| colour 128 x 160 (132 x 162 glass) | P | 50 | 43 | 4 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| UPP8M v6.x | R | 32 | 24 | 0 | ngfxe-node-upp: a SiliconRev row in ngfxe-parts and a revision per block in ngfxe-ip-upp, the SoC table as data (design:soc-as-data) |
| MMC / RS-MMC card | P | 28 | 27 | 0 | ngfxe-part-mem::mmc over the MediaStore (design:media, design:factory-inputs; survey:tiku-wd2) |
| BT102 module (BlueCore2) | P | 25 | 24 | 0 | ngfxe-part-wireless: the 6600's LRB-5 at its CBUS registers and its interrupt line (lrb5: its start, the packets both ways, its sleep, and a controller with nobody around), then a controller with a host peer (survey:tiku-wd2) |
| BT202 module (BlueCore3 ROM) | P | 24 | 23 | 0 | ngfxe-part-wireless: the 6230's BlueCore2 module at its UART and lines (bc213143a: the link, the stack's start, its sleep, and a controller with nobody around for the Bluetooth menus), then a controller with a host peer (survey:tiku-wd2) |
| BCM2048 (Bluetooth and FM) | P | 22 | 17 | 0 | ngfxe-part-wireless: an HCI controller stub at a UART, then a controller with a host peer (survey:tiku-wd2); its FM side on I2C |
| TEA5761 / TEA5760 FM receiver | P | 20 | 19 | 2 | ngfxe-part-wireless::tea5767, a variant (survey:tiku-wd2) |
| a second display | P | 19 | 17 | 0 | ngfxe-part-display: a second panel instance bound to a lid state (design:outer-layers, design:displays) |
| SMIA and SMOP modules (VS6560, VS6650, VW6558, SMIA65, SMIA95) | P | 18 | 15 | 0 | ngfxe-part-camera::sensor (design:architecture; with its phone); the 3220's VGA module 4858023 a CameraModulePart already, its picture through the v3.x accelerator's model (design:architecture) |
| STV0975 / STV0976 camera processor | P | 13 | 8 | 0 | ngfxe-part-camera, a second accelerator module (design:architecture; with its phone) |
| monochrome 96 x 65 | P | 12 | 12 | 0 | ngfxe-part-display, the remaining controllers sized from their panel facts (design:displays) |
| raw sensor modules on CCP (TCM8100MD, TCM8002MD, VV6652) | P | 10 | 10 | 0 | ngfxe-part-camera::sensor behind the compact camera port's block, ngfxe-ip-wd2::ccp (survey:tiku-wd2) |
| TLV320AIC23B audio codec | N | 10 | 9 | 0 | ngfxe-part-audio, on the node that carries it (ngfxe-node-omap1, ngfxe-node-da250); on the 5510 it is behind the mu4 peer and has no model (design:architecture; design:multi-node, design:aux-nodes) |
| HAGAR 5 | P | 10 | 10 | 0 | ngfxe-part-rf::hagar: earlier revisions with their register evidence, and the DCT-3 bus connection (design:architecture; design:upp-rf) |
| TJA4 Bluetooth module | P | 10 | 10 | 0 | ngfxe-part-wireless: the 7610's at its UART and four lines (bluecore2: its start, its sleep, and a controller with links, data and pairing); on the 6230 from HWID 0720 the BlueCore2 module's model answers it (bc213143a: the firmware tells the two apart nowhere at this interface), then the same controller (survey:tiku-wd2) |
| monochrome 96 x 68 | P | 9 | 7 | 5 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| UPP4M v3 | R | 9 | 9 | 0 | ngfxe-node-upp: a SiliconRev row in ngfxe-parts and a revision per block in ngfxe-ip-upp, the SoC table as data (design:soc-as-data) |
| UPP8M v1.x | R | 9 | 9 | 0 | ngfxe-node-upp: the v1.4 SiliconRev row and its block revisions (design:soc-as-data) |
| UPPCosto v1.3 | R | 8 | 6 | 0 | ngfxe-node-upp: a SiliconRev row in ngfxe-parts and a revision per block in ngfxe-ip-upp, the SoC table as data (design:soc-as-data); its radio is inside the die: the item uppcosto-radio, a block of ngfxe-ip-upp |
| UPPCosto's own radio (DRP2) | P | 8 | 6 | 0 | ngfxe-ip-upp: a block of the die, present by the UPPCosto's revision row; no part on the RF bus (design:architecture; design:soc-as-data) |
| the SoC's USB function controller (W2FC) | F | 8 | 8 | 0 | ngfxe-ip-omap::w2fc (survey:tiku-wd2) |
| XBUS and XABUS (UPP to OMAP1510) | N | 7 | 6 | 0 | ngfxe-links: two UART links, LinkKind::Uart with the names XBUS (messages) and XABUS (audio) a field, between the cellular node and ngfxe-node-omap1 (design:architecture; design:multi-node) |
| the OMAP1 application node | N | 7 | 6 | 0 | ngfxe-node-omap1, ngfxe-ip-omap (design:architecture, design:multi-node; its HELEN3 die with design:cores (ARM926EJ-S) and design:bb5 (g2)) |
| OMAP1510 (HELEN) | N | 7 | 6 | 0 | ngfxe-ip-omap and ngfxe-node-omap1 (design:architecture; design:multi-node, design:cores (TI925T)) |
| the OMAP1510's DSP (APE) | N | 7 | 6 | 0 | the slot ape.dsp of ngfxe-node-omap1: a ngfxe-subsys-lead3 instance where the megacell is measured a Lead3, else a ngfxe-subsys-&lt;megacell> of its own; Null first, then its own code, which the application software loads at run time (design:architecture; design:lead3, design:cores (C55x PH3)) |
| UEMC | P | 7 | 6 | 4 | ngfxe-pmic-uem, a backend of its own (design:upp-companions) |
| the ARM9-class core of the first WD2 cores | N | 6 | 6 | 0 | ngfxe-cpu-arm, the TI925T variant first (survey:tiku-wd2; design:cores (TI925T)) |
| DiskOnChip (MDOC) | P | 6 | 5 | 0 | ngfxe-part-mem: a DiskOnChip G3 module over the MediaStore (design:media, design:factory-inputs) |
| the Haze display interface chip | P | 6 | 4 | 0 | ngfxe-part-display, a bridge module (design:architecture; design:displays) |
| driver lcd_sed15g0 | P | 6 | 6 | 0 | ngfxe-part-display, a controller module (design:displays) |
| S5C7338 camera accelerator | P | 6 | 6 | 0 | ngfxe-part-camera, an accelerator module of its own (design:architecture; with its phone) |
| ISP1182 USB device controller | P | 6 | 6 | 0 | ngfxe-part-usb (survey:tiku-wd2) |
| a TIKU block table, 57 rows | F | 5 | 5 | 2 | ngfxe-node-tiku, the SoC table drafted from the region table (survey:tiku-wd2) |
| a sensor on the OMAP1510's camera port | N | 5 | 5 | 0 | ngfxe-part-camera::sensor at the camera port of ngfxe-ip-omap, on ngfxe-node-omap1 (design:architecture; design:multi-node) |
| colour 640 x 200 | P | 5 | 4 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| COP8 keyboard controller | P | 5 | 4 | 0 | ngfxe-part-input::cop8: a keyboard controller at its bus, necessary HLE with a debt row (design:architecture; design:outer-layers; survey:tiku-wd2) |
| the fold-out keyboard's flip microcontroller | P | 5 | 5 | 0 | ngfxe-part-input: a keyboard controller on pins (the pin kit), necessary HLE with a debt row (design:architecture; design:outer-layers; survey:tiku-wd2) |
| two DSP programs, both with the C-DSP head | F | 5 | 5 | 0 | ngfxe-subsys-lead3 with two instances, as lead3-two-programs; the head form to be read first (survey:tiku-wd2) |
| LMBTB016 module | P | 5 | 5 | 0 | ngfxe-part-wireless: an HCI controller stub at a UART, then a controller with a host peer (survey:tiku-wd2) |
| UPP_WD2 v2.x | F | 5 | 5 | 0 | ngfxe-ip-wd2 and ngfxe-node-wd2 (survey:tiku-wd2) |
| BlueCore4 ROM | P | 4 | 4 | 0 | ngfxe-part-wireless: an HCI controller stub at a UART, then a controller with a host peer (survey:tiku-wd2) |
| colour 208 x 208 | P | 4 | 4 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| colour 240 x 320 | P | 4 | 2 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| HONI56F (Honi) | P | 4 | 4 | 0 | ngfxe-part-rf, a module of its own beside helgo behind the one RF die seam (design:architecture; design:upp-rf) |
| driver lcd_om6218 | P | 4 | 4 | 0 | ngfxe-part-display, a controller module (design:displays) |
| driver lcd_twin_uppsuez | P | 4 | 4 | 0 | ngfxe-part-display, a controller module (design:displays) |
| TIKUEDGE v2.0 | F | 4 | 4 | 1 | ngfxe-ip-tiku and ngfxe-node-tiku; the later die in a later step (survey:tiku-wd2) |
| WLAN module | P | 4 | 3 | 0 | ngfxe-part-wireless: a WLAN controller, high-level first, on ngfxe-node-omap1 (design:architecture; at the 9500's start) |
| TMS320DA250 auxiliary DSP | N | 3 | 3 | 0 | ngfxe-node-da250 on ngfxe-cpu-c55x (design:aux-nodes) |
| colour 96 x 65 | P | 3 | 3 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| monochrome 84 x 48 | P | 3 | 3 | 0 | ngfxe-part-display, the remaining controllers sized from their panel facts (design:displays) |
| driver lcd_color_lds171 | P | 3 | 3 | 0 | ngfxe-part-display, a controller module (design:displays) |
| MADI to the auxiliary music DSP | N | 3 | 3 | 0 | ngfxe-links: a UART link, LinkKind::Uart with the name MADI a field, between the cellular node and ngfxe-node-da250 (design:architecture; design:aux-nodes) |
| the DA250 auxiliary DSP node | N | 3 | 3 | 0 | ngfxe-node-da250 (design:aux-nodes) |
| StUF (stacked UPP + flash) | R | 3 | 3 | 0 | ngfxe-node-upp: a SiliconRev row in ngfxe-parts with the stacked flash as its die fit, a revision per block in ngfxe-ip-upp (design:soc-as-data); the flash a fitting of ngfxe-part-mem (design:part-substitution) |
| TIKU v1.2x (WCDMA) | F | 3 | 3 | 0 | ngfxe-node-tiku and ngfxe-ip-tiku, a SiliconRev row; its WCDMA blocks refuse in words and the WCDMA RF set answers identification only: there is no WCDMA world (design:architecture) |
| TSC2046 touch controller | P | 3 | 3 | 2 | ngfxe-part-input: a touch controller on pins (the pin kit) or at the application node's MicroWire, a pointer of the phone's surface (design:architecture; design:outer-layers; survey:tiku-wd2) |
| UPP4M v4.3 | R | 3 | 3 | 0 | ngfxe-node-upp: a SiliconRev row in ngfxe-parts and a revision per block in ngfxe-ip-upp, the SoC table as data (design:soc-as-data) |
| a TIKU block table, 48 rows | F | 2 | 2 | 0 | ngfxe-node-tiku, the SoC table drafted from the region table (survey:tiku-wd2) |
| BRF6150 | P | 2 | 2 | 0 | ngfxe-part-wireless: an HCI controller stub at a UART, then a controller with a host peer (survey:tiku-wd2) |
| colour 208 x 104 | P | 2 | 2 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| a Helgo the documents do not version | P | 2 | 2 | 0 | ngfxe-part-rf::helgo, a variant (survey:tiku-wd2) |
| driver lcd_color_sed15f5 | P | 2 | 2 | 0 | ngfxe-part-display, a controller module (design:displays) |
| driver lcd_fds0242 | P | 2 | 2 | 0 | ngfxe-part-display, a controller module (design:displays) |
| driver lcd_om4073 | P | 2 | 2 | 0 | ngfxe-part-display, a controller module (design:displays) |
| driver lcd_sed15b0 | P | 2 | 2 | 0 | ngfxe-part-display, a controller module (design:displays) |
| TEA5777 AM/FM receiver | P | 2 | 2 | 0 | ngfxe-part-wireless, a receiver module of its own beside tea5767 (survey:tiku-wd2's pattern) |
| a TIKU block table, 54 rows | F | 1 | 1 | 0 | ngfxe-node-tiku, the SoC table drafted from the region table (survey:tiku-wd2) |
| colour 640 x 320 | P | 1 | 1 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| driver lcd_color_lq020b8ds01 | P | 1 | 1 | 0 | ngfxe-part-display, a controller module (design:displays) |
| driver lcd_color_siriustwin | P | 1 | 1 | 0 | ngfxe-part-display, a controller module (design:displays) |
| driver lcd_pcf8814 | P | 1 | 1 | 0 | ngfxe-part-display, a controller module (design:displays) |
| driver lcd_twin_qvga | P | 1 | 1 | 0 | ngfxe-part-display, a controller module (design:displays) |
| STV0984 camera processor | P | 1 | 1 | 0 | ngfxe-part-camera, an accelerator module of its own (design:architecture; with its phone) |

An order that completes the most product types soonest. Over the 154 product types in scope whose builds the census read (166 are in scope in all): 29 of them need nothing written today. Each step writes the one thing that completes the most product types; where no single thing completes any, the thing the most unfinished product types need.

| Step | Write | Class | Completes | Complete so far | Completed product types |
|---:|---|---|---:|---:|---|
| 1 | colour 128 x 160 (132 x 162 glass) | P | 4 | 33 | [1661](../../src/product-catalog/data/dct4/1661-rh121/facts.yaml) `RH-121`, [1662](../../src/product-catalog/data/dct4/1662-rh122/facts.yaml) `RH-122`, [2680 slide](../../src/product-catalog/data/dct4/2680-slide-rm500/facts.yaml) `RM-500`, [5030](../../src/product-catalog/data/dct4/5030-rm524/facts.yaml) `RM-524` |
| 2 | monochrome 96 x 68 | P | 4 | 37 | [1110](../../src/product-catalog/data/dct4/1110-rh70/facts.yaml) `RH-70`, [1112](../../src/product-catalog/data/dct4/1112-rh92/facts.yaml) `RH-92`, [1112](../../src/product-catalog/data/dct4/1112-rh93/facts.yaml) `RH-93`, [1202](../../src/product-catalog/data/dct4/1202-rh112/facts.yaml) `RH-112` |
| 3 | UEMC | P | 4 | 41 | [2650](../../src/product-catalog/data/dct4/2650-rh53/facts.yaml) `RH-53`, [2651](../../src/product-catalog/data/dct4/2651-rh54/facts.yaml) `RH-54`, [3100](../../src/product-catalog/data/dct4/3100-rh19/facts.yaml) `RH-19`, [3200](../../src/product-catalog/data/dct4/3200-rh30/facts.yaml) `RH-30` |
| 4 | UPP8M v6.x | R | 3 | 44 | [1680 classic](../../src/product-catalog/data/dct4/1680-classic-rm394/facts.yaml) `RM-394`, [1680 classic](../../src/product-catalog/data/dct4/1680-classic-rm490/facts.yaml) `RM-490`, [7070 Prism](../../src/product-catalog/data/dct4/7070-prism-rh116/facts.yaml) `RH-116` |
| 5 | TEA5761 / TEA5760 FM receiver | P | 3 | 47 | [2310](../../src/product-catalog/data/dct4/2310-rm189/facts.yaml) `RM-189`, [7260](../../src/product-catalog/data/dct4/7260-rm17/facts.yaml) `RM-17`, [7360](../../src/product-catalog/data/dct4/7360-rm127/facts.yaml) `RM-127` |
| 6 | UPP4M v3 | R | 2 | 49 | [6030](../../src/product-catalog/data/dct4/6030-rm74/facts.yaml) `RM-74`, [6030b](../../src/product-catalog/data/dct4/6030b-rm225/facts.yaml) `RM-225` |
| 7 | driver lcd_twin_uppsuez | P | 4 | 53 | [6060](../../src/product-catalog/data/dct4/6060-rh73/facts.yaml) `RH-73`, [6060](../../src/product-catalog/data/dct4/6060-rh97/facts.yaml) `RH-97`, [6061](../../src/product-catalog/data/dct4/6061-rh74/facts.yaml) `RH-74`, [6061](../../src/product-catalog/data/dct4/6061-rh98/facts.yaml) `RH-98` |
| 8 | UPP4M v4.3 | R | 3 | 56 | [2610](../../src/product-catalog/data/dct4/2610-rh86/facts.yaml) `RH-86`, [2610](../../src/product-catalog/data/dct4/2610-rh87/facts.yaml) `RH-87`, [2626](../../src/product-catalog/data/dct4/2626-rm291/facts.yaml) `RM-291` |
| 9 | a TIKU block table, 57 rows | F | 2 | 58 | [6170](../../src/product-catalog/data/dct4/6170-rm85/facts.yaml) `RM-85`, [7270](../../src/product-catalog/data/dct4/7270-rm9/facts.yaml) `RM-9` |
| 10 | TSC2046 touch controller | P | 2 | 60 | [3108](../../src/product-catalog/data/dct4/3108-rh6/facts.yaml) `RH-6`, [6108](../../src/product-catalog/data/dct4/6108-rh4/facts.yaml) `RH-4` |
| 11 | BT202 module (BlueCore3 ROM) | P | 1 | 61 | [6021](../../src/product-catalog/data/dct4/6021-rm94/facts.yaml) `RM-94` |
| 12 | BCM2048 (Bluetooth and FM) | P | 1 | 62 | [2323 classic](../../src/product-catalog/data/dct4/2323-classic-rm543/facts.yaml) `RM-543` |
| 13 | a second display | P | 4 | 66 | [2660](../../src/product-catalog/data/dct4/2660-rm292/facts.yaml) `RM-292`, [2660](../../src/product-catalog/data/dct4/2660-rm293/facts.yaml) `RM-293`, [2760](../../src/product-catalog/data/dct4/2760-rm259/facts.yaml) `RM-259`, [6101b](../../src/product-catalog/data/dct4/6101b-rm77/facts.yaml) `RM-77` |
| 14 | STV0975 / STV0976 camera processor | P | 4 | 70 | [2320 classic](../../src/product-catalog/data/dct4/2320-classic-rm515/facts.yaml) `RM-515`, [2600 classic](../../src/product-catalog/data/dct4/2600-classic-rm340/facts.yaml) `RM-340`, [2600 classic](../../src/product-catalog/data/dct4/2600-classic-rm341/facts.yaml) `RM-341`, [2720 fold](../../src/product-catalog/data/dct4/2720-fold-rm519/facts.yaml) `RM-519` |
| 15 | SMIA and SMOP modules (VS6560, VS6650, VW6558, SMIA65, SMIA95) | P | 4 | 74 | [1680 classic](../../src/product-catalog/data/dct4/1680-classic-rm395/facts.yaml) `RM-395`, [2220 slide](../../src/product-catalog/data/dct4/2220-slide-rm590/facts.yaml) `RM-590`, [2330 classic](../../src/product-catalog/data/dct4/2330-classic-rm512/facts.yaml) `RM-512`, [2760h](../../src/product-catalog/data/dct4/2760h-rm391/facts.yaml) `RM-391` |
| 16 | S5C7338 camera accelerator | P | 5 | 79 | [2630](../../src/product-catalog/data/dct4/2630-rm298/facts.yaml) `RM-298`, [2630](../../src/product-catalog/data/dct4/2630-rm299/facts.yaml) `RM-299`, [2760](../../src/product-catalog/data/dct4/2760-rm258/facts.yaml) `RM-258`, [6070](../../src/product-catalog/data/dct4/6070-rm166/facts.yaml) `RM-166`, [6070b](../../src/product-catalog/data/dct4/6070b-rm167/facts.yaml) `RM-167` |
| 17 | BlueCore4 ROM | P | 3 | 82 | [6101](../../src/product-catalog/data/dct4/6101-rm76/facts.yaml) `RM-76`, [6102i](../../src/product-catalog/data/dct4/6102i-rm162/facts.yaml) `RM-162`, [6103](../../src/product-catalog/data/dct4/6103-rm161/facts.yaml) `RM-161` |
| 18 | the Haze display interface chip | P | 2 | 84 | [2680 slide](../../src/product-catalog/data/dct4/2680-slide-rm392/facts.yaml) `RM-392`, [2680 slide](../../src/product-catalog/data/dct4/2680-slide-rm393/facts.yaml) `RM-393` |
| 19 | colour 240 x 320 | P | 2 | 86 | [5000](../../src/product-catalog/data/dct4/5000-rm362/facts.yaml) `RM-362`, [7100 Supernova](../../src/product-catalog/data/dct4/7100-supernova-rm438/facts.yaml) `RM-438` |
| 20 | TIKUEDGE v2.0 | F | 1 | 87 | [6230i](../../src/product-catalog/data/dct4/6230i-rm73/facts.yaml) `RM-73` |
| 21 | driver lcd_color_siriustwin | P | 1 | 88 | [7200](../../src/product-catalog/data/dct4/7200-rh23/facts.yaml) `RH-23` |
| 22 | MMC / RS-MMC card | P | 0 | 88 | — |
| 23 | BT102 module (BlueCore2) | P | 0 | 88 | — |
| 24 | the fold-out keyboard's flip microcontroller | P | 3 | 91 | [6820](../../src/product-catalog/data/dct4/6820-nhl9/facts.yaml) `NHL-9`, [6820](../../src/product-catalog/data/dct4/6820-rh26/facts.yaml) `RH-26`, [6822](../../src/product-catalog/data/dct4/6822-rm69/facts.yaml) `RM-69` |
| 25 | HAGAR 5 | P | 2 | 93 | [6800](../../src/product-catalog/data/dct4/6800-nhl6/facts.yaml) `NHL-6`, [6800a](../../src/product-catalog/data/dct4/6800a-nsb9/facts.yaml) `NSB-9` |
| 26 | HONI56F (Honi) | P | 1 | 94 | [6810](../../src/product-catalog/data/dct4/6810-rm2/facts.yaml) `RM-2` |
| 27 | monochrome 96 x 65 | P | 0 | 94 | — |
| 28 | driver lcd_om6218 | P | 4 | 98 | [1100](../../src/product-catalog/data/dct4/1100-rh18/facts.yaml) `RH-18`, [1100](../../src/product-catalog/data/dct4/1100-rh36/facts.yaml) `RH-36`, [1100](../../src/product-catalog/data/dct4/1100-rh38/facts.yaml) `RH-38`, [1101](../../src/product-catalog/data/dct4/1101-rh75/facts.yaml) `RH-75` |
| 29 | TEA5777 AM/FM receiver | P | 2 | 100 | [2300](../../src/product-catalog/data/dct4/2300-rm4/facts.yaml) `RM-4`, [2300](../../src/product-catalog/data/dct4/2300-rm5/facts.yaml) `RM-5` |
| 30 | UPP8M v1.x | R | 1 | 101 | [6310i](../../src/product-catalog/data/dct4/6310i-npl1/facts.yaml) `NPL-1` |
| 31 | driver lcd_fds0242 | P | 2 | 103 | [3510](../../src/product-catalog/data/dct4/3510-nhm8/facts.yaml) `NHM-8`, [6310](../../src/product-catalog/data/dct4/6310-npe4/facts.yaml) `NPE-4` |
| 32 | driver lcd_sed15b0 | P | 2 | 105 | [6510](../../src/product-catalog/data/dct4/6510-npm9/facts.yaml) `NPM-9`, [6590](../../src/product-catalog/data/dct4/6590-nsm9dx/facts.yaml) `NSM-9DX` |
| 33 | monochrome 84 x 48 | P | 1 | 106 | [8910](../../src/product-catalog/data/dct4/8910-nhm4/facts.yaml) `NHM-4` |
| 34 | driver lcd_om4073 | P | 2 | 108 | [8310](../../src/product-catalog/data/dct4/8310-nhm7/facts.yaml) `NHM-7`, [8390](../../src/product-catalog/data/dct4/8390-nsb8/facts.yaml) `NSB-8` |
| 35 | driver lcd_pcf8814 | P | 1 | 109 | [3590](../../src/product-catalog/data/dct4/3590-npm8/facts.yaml) `NPM-8` |
| 36 | raw sensor modules on CCP (TCM8100MD, TCM8002MD, VV6652) | P | 0 | 109 | — |
| 37 | the SoC's USB function controller (W2FC) | F | 3 | 112 | [6170](../../src/product-catalog/data/dct4/6170-rm47/facts.yaml) `RM-47`, [6170b](../../src/product-catalog/data/dct4/6170b-rm48/facts.yaml) `RM-48`, [7270](../../src/product-catalog/data/dct4/7270-rm8/facts.yaml) `RM-8` |
| 38 | TJA4 Bluetooth module | P | 2 | 114 | [6230](../../src/product-catalog/data/dct4/6230-rh12/facts.yaml) `RH-12`, [6230b](../../src/product-catalog/data/dct4/6230b-rh28/facts.yaml) `RH-28` |
| 39 | ISP1182 USB device controller | P | 6 | 120 | [3230](../../src/product-catalog/data/dct4/3230-rm51/facts.yaml) `RM-51`, [6260](../../src/product-catalog/data/dct4/6260-rm25/facts.yaml) `RM-25`, [6670](../../src/product-catalog/data/dct4/6670-rh67/facts.yaml) `RH-67`, [6670b](../../src/product-catalog/data/dct4/6670b-rh68/facts.yaml) `RH-68`, [7610](../../src/product-catalog/data/dct4/7610-rh51/facts.yaml) `RH-51`, [7610b](../../src/product-catalog/data/dct4/7610b-rh52/facts.yaml) `RH-52` |
| 40 | two DSP programs, both with the C-DSP head | F | 1 | 121 | [6111](../../src/product-catalog/data/dct4/6111-rm82/facts.yaml) `RM-82` |

33 of those product types are still unfinished after these steps.


#### `bb5/`

| To write | Class | Product types in scope that need it | of which with builds read | Completes alone | Where it lands |
|---|---|---:|---:|---:|---|
| the RAP family | F | 199 | 190 | 0 | ngfxe-products-rap, ngfxe-node-rap (one crate for the RAP line, a SoC table per die line), ngfxe-ip-rap, ngfxe-ip-primecell (design:architecture; design:bb5 (g1)), after scope:bb5-security |
| the RAP's DSP, its program in a partition | F | 199 | 190 | 0 | the slot rap.dsp (cmt.dsp beside an application node) of ngfxe-node-rap, its program the DSP0 partition of the layout: a ngfxe-subsys-lead3 instance where the megacell is measured a Lead3, else a ngfxe-subsys-&lt;megacell> of its own; Null first, then its own code, no stand-in planned (design:architecture; design:lead3, design:cores (C55x PH3)) |
| DDR SDRAM | P | 174 | 165 | 0 | ngfxe-part-mem: a plain RAM store (design:architecture; design:media) |
| miniSD / microSD card | P | 163 | 155 | 0 | ngfxe-part-mem, an SD card over the MediaStore (design:media) |
| the ARM926 class (by the code) | N | 109 | 109 | 0 | ngfxe-cpu-arm, an ARM926EJ-S variant (design:cores (ARM926EJ-S)) |
| VILMA / AVILMA / AVILMAS | P | 109 | 106 | 0 | ngfxe-pmic-retu: a revision of the Retu lineage, register-compatible for what the public driver reads; the full map [S] (design:architecture) |
| BETTY | P | 107 | 104 | 0 | ngfxe-pmic-tahvo: a revision of the Tahvo lineage, register-compatible for what the public driver reads; the full map [S] (design:architecture) |
| colour 240 x 320 | P | 101 | 100 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| MuxOneNAND ('M3') | P | 94 | 87 | 0 | ngfxe-part-mem::onenand, with its boot RAM and buffers: a boot medium over the MediaStore (design:architecture; design:media) |
| BTHFM Bluetooth and FM module | P | 85 | 85 | 0 | ngfxe-part-wireless: an HCI controller stub at a UART (survey:tiku-wd2's pattern) |
| the ARM11 class (by the code) | N | 78 | 78 | 0 | ngfxe-cpu-arm: the ARMv6 variants Arm1136jfsLe and Arm1176jzfsLe, VFP as integer soft-float (design:architecture: design:cores (ARMv6), with the first RAPIDO, RAPIDO YAWE or RAPUYAMA phone or the OMAP2420 node) |
| Ahneus (AHNEUS203A / 204A) | P | 65 | 62 | 0 | ngfxe-part-rf, a module of its own for the GSM side (design:architecture: design:upp-rf's pattern); its WCDMA side answers identification only: there is no WCDMA world |
| TI TPA6130A2 / TPA6140A2 headphone amplifiers | P | 62 | 54 | 0 | ngfxe-part-audio: a module on a transaction-level I2C target (design:architecture; with its phone) |
| an accelerometer (LIS302DL, LIS3LV02DQ, ADXL340) | P | 56 | 50 | 0 | ngfxe-part-sensor: a module on a transaction-level I2C or SPI target (design:architecture; with its phone) |
| GPS5300 / GPS5350 | P | 53 | 52 | 0 | ngfxe-part-wireless: a receiver stub on a transaction-level I2C target, high-level first (design:architecture; survey:tiku-wd2's pattern) |
| BlueCore4 ROM | P | 51 | 49 | 0 | ngfxe-part-wireless: an HCI controller stub at a UART, then a controller with a host peer (survey:tiku-wd2) |
| STV0984 camera processor | P | 51 | 50 | 0 | ngfxe-part-camera, an accelerator module of its own (design:architecture; with its phone) |
| Retu | P | 50 | 50 | 0 | ngfxe-pmic-retu (design:bb5 (g1)) |
| Tahvo | P | 50 | 50 | 0 | ngfxe-pmic-tahvo (design:bb5 (g1); Tahvo at CBUS 2 by an outside source) |
| colour 320 x 240 (landscape) | P | 47 | 46 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| RAPIDO YAWE v1.1x | F | 45 | 44 | 0 | ngfxe-node-rap: a row of its die line's SoC table, with ngfxe-ip-rap and ngfxe-ip-primecell (design:architecture; design:bb5 (g1)) |
| BCM2048 (Bluetooth and FM) | P | 43 | 42 | 0 | ngfxe-part-wireless: an HCI controller stub at a UART, then a controller with a host peer (survey:tiku-wd2); its FM side on I2C |
| LED controllers on I2C (LP5521, LP5522, LP5523, TCA6507) | P | 42 | 42 | 0 | ngfxe-part-power::light: an LED controller on a transaction-level I2C target (design:architecture; with its phone) |
| Vapaus | P | 39 | 39 | 0 | ngfxe-part-rf, a module of its own for the GSM side (design:architecture: design:upp-rf's pattern); its WCDMA side answers identification only: there is no WCDMA world |
| TEA5761 / TEA5760 FM receiver | P | 37 | 36 | 0 | ngfxe-part-wireless::tea5767, a variant (survey:tiku-wd2) |
| a high-speed USB transceiver on ULPI (ISP1504 / ISP1704 / ISP1707) | P | 37 | 32 | 0 | ngfxe-part-usb: a ULPI PHY beside the controller (design:architecture; survey:tiku-wd2's pattern) |
| TI DM299 / DM500 / DM501x ('Julie') | P | 34 | 33 | 0 | ngfxe-part-camera: a model at its SPI and camera-port interface (necessary HLE, a debt row; design:aux-nodes), first one that answers that there is no camera (design:architecture; with its phone) |
| Ahne (AHNE301A / 400A / 401A) | P | 32 | 32 | 0 | ngfxe-part-rf, a module of its own for the GSM side (design:architecture: design:upp-rf's pattern) |
| RAP3GS v2.0 | F | 32 | 30 | 0 | ngfxe-node-rap: a row of its die line's SoC table, with ngfxe-ip-rap and ngfxe-ip-primecell (design:architecture; design:bb5 (g1)) |
| RAPGSM v1.1 | F | 32 | 32 | 0 | ngfxe-node-rap: a row of its die line's SoC table, with ngfxe-ip-rap and ngfxe-ip-primecell (design:architecture; design:bb5 (g1)) |
| TI TLV320DAC33 / AIC33 / AIC3254 | P | 31 | 30 | 0 | ngfxe-part-audio: a module on a transaction-level I2C target (design:architecture; with its phone) |
| colour 128 x 160 (132 x 162 glass) | P | 30 | 29 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| Gazoo | P | 29 | 23 | 0 | ngfxe-pmic-gazoo: the Gazoo lineage, one energy-management ASIC in place of the Retu and Tahvo pair (design:architecture) |
| RAPUYAMA v1.1x | F | 28 | 22 | 0 | ngfxe-node-rap: a row of its die line's SoC table, with ngfxe-ip-rap and ngfxe-ip-primecell (design:architecture; design:bb5 (g1)) |
| the BB5 CMT to APE link (eight wires) | N | 25 | 25 | 0 | ngfxe-links: a framed link, LinkKind::Frame with the name SSI a field; its ends ngfxe-ip-omap::ssi or ngfxe-ip-nomadik::ssi and the modem's in ngfxe-ip-rap (design:architecture; design:multi-node) |
| HELEN3 (OMAP1710) | N | 24 | 24 | 0 | ngfxe-node-omap1 with a HELEN3 die row, its blocks in ngfxe-ip-omap (design:architecture; design:multi-node; design:cores (ARM926EJ-S)) |
| HELEN3's C55x DSP (APE) | N | 24 | 24 | 0 | the slot ape.dsp of ngfxe-node-omap1: a ngfxe-subsys-lead3 instance where the megacell is measured a Lead3, else a ngfxe-subsys-&lt;megacell> of its own; Null first, then its own code (design:architecture; design:lead3, design:cores (C55x PH3)) |
| the OMAP1 application node | N | 24 | 24 | 0 | ngfxe-node-omap1, ngfxe-ip-omap (design:architecture, design:multi-node; its HELEN3 die with design:cores (ARM926EJ-S) and design:bb5 (g2)) |
| Pearl | P | 24 | 18 | 0 | ngfxe-pmic-gazoo: a revision of the Gazoo lineage, register-compatible for what its driver reads; the full map [S] (design:architecture) |
| TSL2563 ambient light sensor | P | 22 | 22 | 0 | ngfxe-part-sensor: a module on a transaction-level I2C target (design:architecture; with its phone) |
| ST STLC4550 / STLC4560 WLAN with RF5924 | P | 21 | 21 | 0 | ngfxe-part-wireless: a WLAN controller that takes its software from the host, high-level first (design:architecture; survey:tiku-wd2's pattern) |
| AK8974 magnetometer | P | 18 | 13 | 0 | ngfxe-part-sensor: a module on a transaction-level I2C target (design:architecture; with its phone) |
| colour 640 x 360 (nHD) | P | 18 | 12 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| RAPS v3.0x | F | 18 | 18 | 0 | ngfxe-node-rap: a row of its die line's SoC table, with ngfxe-ip-rap and ngfxe-ip-primecell (design:architecture; design:bb5 (g1)) |
| eMMC | P | 17 | 13 | 0 | ngfxe-part-mem::mmc over the media store, as a soldered device (design:media, design:factory-inputs): the slot's content is product data |
| RAP3G v2.x | F | 17 | 17 | 0 | ngfxe-node-rap: a row of its die line's SoC table, with ngfxe-ip-rap and ngfxe-ip-primecell (design:architecture; design:bb5 (g1)) |
| Epson S1D13742 / 13743 / 13745 / 13747 display controllers | P | 17 | 17 | 0 | ngfxe-part-display, a bridge module as the Haze (design:architecture; design:displays) |
| Hinku and Vinku | P | 14 | 14 | 0 | ngfxe-part-rf, a module of its own for the GSM side (design:architecture: design:upp-rf's pattern); its WCDMA side answers identification only: there is no WCDMA world |
| TI OMAP-DM290 ('GoldenEye') | P | 13 | 13 | 0 | ngfxe-part-camera: a model at its SPI and camera-port interface (necessary HLE, a debt row; design:aux-nodes), first one that answers that there is no camera (design:architecture; with its phone) |
| PIHI RF module | P | 13 | 13 | 0 | ngfxe-part-rf, a module of its own for the GSM side (design:architecture: design:upp-rf's pattern); its WCDMA side answers identification only: there is no WCDMA world |
| a WLAN module ('Size 4.0', Murata LBWA19) | P | 13 | 13 | 0 | ngfxe-part-wireless: a WLAN controller that takes its software from the host, high-level first (design:architecture; survey:tiku-wd2's pattern) |
| Epson S1D13771 graphics engine | P | 12 | 12 | 0 | ngfxe-part-display, a bridge module: the graphics engine and its TV-out encoder at their host interface (design:architecture; design:displays) |
| Menelaus | P | 11 | 11 | 0 | ngfxe-pmic-menelaus, on the OMAP2 node's own I2C (design:architecture; with ngfxe-node-omap2) |
| the OMAP2420 application node | N | 11 | 11 | 0 | ngfxe-node-omap2 (SocKind::Omap2), with ngfxe-ip-omap for TI's blocks and ngfxe-pmic-menelaus on its own I2C; node id ape (design:architecture; with its first phone, after a HELEN3 phone runs) |
| OMAP2420 | N | 11 | 11 | 0 | ngfxe-node-omap2 (SocKind::Omap2), with ngfxe-ip-omap for TI's blocks and ngfxe-pmic-menelaus on its own I2C; its ARM1136 an ARMv6 variant of ngfxe-cpu-arm (design:architecture; with its first phone) |
| BRF6150 | P | 10 | 10 | 0 | ngfxe-part-wireless: an HCI controller stub at a UART, then a controller with a host peer (survey:tiku-wd2) |
| MMC / RS-MMC card | P | 10 | 10 | 0 | ngfxe-part-mem::mmc over the MediaStore (design:media, design:factory-inputs; survey:tiku-wd2) |
| LM8323 keypad controller | P | 9 | 9 | 0 | ngfxe-part-input: a keypad controller on a transaction-level I2C target, necessary HLE with a debt row (design:architecture; design:outer-layers) |
| RAPIDO v1.1x | F | 9 | 9 | 0 | ngfxe-node-rap: a row of its die line's SoC table, with ngfxe-ip-rap and ngfxe-ip-primecell (design:architecture; design:bb5 (g1)) |
| RAPS2 / RAP3GS2 v4 | F | 9 | 9 | 0 | ngfxe-node-rap: a row of its die line's SoC table, with ngfxe-ip-rap and ngfxe-ip-primecell (design:architecture; design:bb5 (g1)) |
| a second display | P | 9 | 9 | 0 | ngfxe-part-display: a second panel instance bound to a lid state (design:outer-layers, design:displays) |
| TSC2004 touch controller | P | 9 | 9 | 0 | ngfxe-part-input: a touch controller on a transaction-level I2C target, a pointer of the phone's surface (design:architecture; design:outer-layers) |
| the Linko RF set | P | 8 | 2 | 0 | ngfxe-part-rf, a module of its own for the GSM side (design:architecture: design:upp-rf's pattern); its WCDMA side answers identification only: there is no WCDMA world |
| RF9006 / RF9009 | P | 8 | 8 | 0 | ngfxe-part-rf, a module of its own for the GSM side (design:architecture: design:upp-rf's pattern) |
| STV0986 camera processor | P | 8 | 8 | 0 | ngfxe-part-camera, an accelerator module of its own (design:architecture; with its phone) |
| Si4713 FM transmitter | P | 7 | 7 | 0 | ngfxe-part-wireless: an FM transmitter module on a transaction-level I2C target (design:architecture; survey:tiku-wd2's pattern) |
| ST STLC4370 WLAN | P | 7 | 7 | 0 | ngfxe-part-wireless: a WLAN controller that takes its software from the host, high-level first (design:architecture; survey:tiku-wd2's pattern) |
| Broadcom BCM2727B multimedia processor | P | 6 | 0 | 0 | ngfxe-part-display: a model at its host interface, MeSSI in and the panel out (necessary HLE, a debt row), its camera side in ngfxe-part-camera; listed until the rest of BB5 runs (design:architecture; design:aux-nodes) |
| BT202 module (BlueCore3 ROM) | P | 6 | 6 | 0 | ngfxe-part-wireless: the 6230's BlueCore2 module at its UART and lines (bc213143a: the link, the stack's start, its sleep, and a controller with nobody around for the Bluetooth menus), then a controller with a host peer (survey:tiku-wd2) |
| ISP1302 USB transceiver | P | 6 | 6 | 0 | ngfxe-part-usb: a transceiver on a transaction-level I2C target (design:architecture; survey:tiku-wd2's pattern) |
| TI WL1271 (WLAN, Bluetooth, FM) | P | 6 | 0 | 0 | ngfxe-part-wireless: a WLAN controller that takes its software from the host, high-level first; WLAN, Bluetooth and FM in one chip are one module (design:architecture; survey:tiku-wd2's pattern) |
| capacitive key controllers (ATtiny44, AD7142, AD7147, Quantum QT) | P | 5 | 5 | 0 | ngfxe-part-input: a capacitive-key controller, high-level first: necessary HLE with a debt row (design:architecture; design:outer-layers) |
| a DVB-H receiver | P | 5 | 5 | 0 | ngfxe-part-wireless: a receiver at its SPI interface, high-level first; a broadcast is a world part (design:architecture) |
| HuginPM (PMB3280) | P | 5 | 5 | 0 | ngfxe-part-rf, a variant of the Hugin module (design:architecture: design:upp-rf's pattern) |
| RAP3G v3.0 | F | 5 | 5 | 0 | ngfxe-node-rap: a row of its die line's SoC table, with ngfxe-ip-rap and ngfxe-ip-primecell (design:architecture; design:bb5 (g1)) |
| colour 352 x 416 | P | 4 | 4 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| TMP105 temperature sensor | P | 4 | 4 | 0 | ngfxe-part-sensor: a module on a transaction-level I2C target (design:architecture; with its phone) |
| COP8 keyboard controller | P | 3 | 3 | 0 | ngfxe-part-input::cop8: a keyboard controller at its bus, necessary HLE with a debt row (design:architecture; design:outer-layers; survey:tiku-wd2) |
| RAP3GS v3.02 | F | 3 | 3 | 0 | ngfxe-node-rap: a row of its die line's SoC table, with ngfxe-ip-rap and ngfxe-ip-primecell (design:architecture; design:bb5 (g1)) |
| CSR BlueCore7 (BC7820, with FM) | P | 2 | 2 | 0 | ngfxe-part-wireless: an HCI controller stub at a UART (survey:tiku-wd2's pattern) |
| Broadcom BCM4329 (WLAN and Bluetooth) | P | 2 | 2 | 0 | ngfxe-part-wireless: a WLAN controller that takes its software from the host, high-level first; WLAN and Bluetooth in one chip are one module (design:architecture; survey:tiku-wd2's pattern) |
| TI BL6450 (Bluetooth and FM) | P | 2 | 2 | 0 | ngfxe-part-wireless: an HCI controller stub at a UART (survey:tiku-wd2's pattern) |
| the N91's hard disk | P | 2 | 2 | 0 | ngfxe-part-mem::mmc over the MediaStore: a disk-backed device read through a 64-bit view (design:architecture; design:media) |
| NXP PN512 / PN5120 NFC modem | P | 2 | 2 | 0 | ngfxe-part-wireless: a front end on a transaction-level I2C target, high-level first; a tag or a reader in its field is a world part (design:architecture) |
| the Nomadik STn8815 application node | N | 2 | 2 | 0 | ngfxe-node-nomadik (SocKind::Nomadik), with ngfxe-ip-nomadik and ngfxe-pmic-touareg; node id ape (design:architecture; with its first phone, the last of BB5's application nodes) |
| Nomadik STn8815 | N | 2 | 2 | 0 | ngfxe-node-nomadik (SocKind::Nomadik), with ngfxe-ip-nomadik and ngfxe-pmic-touareg (design:architecture; with its first phone) |
| Touareg | P | 2 | 2 | 0 | ngfxe-pmic-touareg, on the Nomadik node (design:architecture; with ngfxe-node-nomadik) |
| TI WL1251 WLAN | P | 2 | 2 | 0 | ngfxe-part-wireless: a WLAN controller that takes its software from the host, high-level first (design:architecture; survey:tiku-wd2's pattern) |
| colour 208 x 208 | P | 1 | 1 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| colour 320 x 480 (HVGA) | P | 1 | 1 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |
| colour 800 x 352 | P | 1 | 1 | 0 | ngfxe-part-display, the controller sized from the panel's facts (design:displays) |

An order that completes the most product types soonest. Over the 190 product types in scope whose builds the census read (199 are in scope in all): 0 of them need nothing written today. Each step writes the one thing that completes the most product types; where no single thing completes any, the thing the most unfinished product types need.

| Step | Write | Class | Completes | Complete so far | Completed product types |
|---:|---|---|---:|---:|---|
| 1 | the RAP family | F | 0 | 0 | — |
| 2 | the RAP's DSP, its program in a partition | F | 0 | 0 | — |
| 3 | DDR SDRAM | P | 0 | 0 | — |
| 4 | miniSD / microSD card | P | 0 | 0 | — |
| 5 | the ARM926 class (by the code) | N | 0 | 0 | — |
| 6 | VILMA / AVILMA / AVILMAS | P | 0 | 0 | — |
| 7 | BETTY | P | 0 | 0 | — |
| 8 | RAP3GS v2.0 | F | 2 | 2 | [3555](../../src/product-catalog/data/bb5/3555-rm257/facts.yaml) `RM-257`, [5610 XpressMusic](../../src/product-catalog/data/bb5/5610-xpressmusic-rm242/facts.yaml) `RM-242` |
| 9 | RAPGSM v1.1 | F | 1 | 3 | [7500 Prism](../../src/product-catalog/data/bb5/7500-prism-rm250/facts.yaml) `RM-250` |
| 10 | colour 240 x 320 | P | 0 | 3 | — |
| 11 | MuxOneNAND ('M3') | P | 0 | 3 | — |
| 12 | the ARM11 class (by the code) | N | 2 | 5 | [C3-01](../../src/product-catalog/data/bb5/c3-01-rm776/facts.yaml) `RM-776`, [X3-02](../../src/product-catalog/data/bb5/x3-02-rm775/facts.yaml) `RM-775` |
| 13 | RAPIDO YAWE v1.1x | F | 1 | 6 | [E51](../../src/product-catalog/data/bb5/e51-rm426/facts.yaml) `RM-426` |
| 14 | colour 640 x 360 (nHD) | P | 1 | 7 | [5250](../../src/product-catalog/data/bb5/5250-rm684/facts.yaml) `RM-684` |
| 15 | BTHFM Bluetooth and FM module | P | 0 | 7 | — |
| 16 | Ahneus (AHNEUS203A / 204A) | P | 0 | 7 | — |
| 17 | RAPS v3.0x | F | 1 | 8 | [2730 classic](../../src/product-catalog/data/bb5/2730-classic-rm579/facts.yaml) `RM-579` |
| 18 | BCM2048 (Bluetooth and FM) | P | 1 | 9 | [5130 XpressMusic](../../src/product-catalog/data/bb5/5130-xpressmusic-rm495/facts.yaml) `RM-495` |
| 19 | TI TLV320DAC33 / AIC33 / AIC3254 | P | 2 | 11 | [5220 XpressMusic](../../src/product-catalog/data/bb5/5220-xpressmusic-rm410/facts.yaml) `RM-410`, [5220 XpressMusic](../../src/product-catalog/data/bb5/5220-xpressmusic-rm411/facts.yaml) `RM-411` |
| 20 | TI TPA6130A2 / TPA6140A2 headphone amplifiers | P | 1 | 12 | [7210 Supernova](../../src/product-catalog/data/bb5/7210-supernova-rm436/facts.yaml) `RM-436` |
| 21 | RF9006 / RF9009 | P | 3 | 15 | [2700 classic](../../src/product-catalog/data/bb5/2700-classic-rm561/facts.yaml) `RM-561`, [5310 XpressMusic](../../src/product-catalog/data/bb5/5310-xpressmusic-rm303/facts.yaml) `RM-303`, [5310 XpressMusic](../../src/product-catalog/data/bb5/5310-xpressmusic-rm304/facts.yaml) `RM-304` |
| 22 | Epson S1D13771 graphics engine | P | 2 | 17 | [7310 Supernova](../../src/product-catalog/data/bb5/7310-supernova-rm378/facts.yaml) `RM-378`, [7310 Supernova](../../src/product-catalog/data/bb5/7310-supernova-rm379/facts.yaml) `RM-379` |
| 23 | TI OMAP-DM290 ('GoldenEye') | P | 1 | 18 | [7390](../../src/product-catalog/data/bb5/7390-rm140/facts.yaml) `RM-140` |
| 24 | TI BL6450 (Bluetooth and FM) | P | 1 | 19 | [2730 classic](../../src/product-catalog/data/bb5/2730-classic-rm578/facts.yaml) `RM-578` |
| 25 | colour 128 x 160 (132 x 162 glass) | P | 1 | 20 | [2690](../../src/product-catalog/data/bb5/2690-rm635/facts.yaml) `RM-635` |
| 26 | BlueCore4 ROM | P | 2 | 22 | [3555](../../src/product-catalog/data/bb5/3555-rm277/facts.yaml) `RM-277`, [3610 fold](../../src/product-catalog/data/bb5/3610-fold-rm429/facts.yaml) `RM-429` |
| 27 | STV0984 camera processor | P | 1 | 23 | [6555](../../src/product-catalog/data/bb5/6555-rm271/facts.yaml) `RM-271` |
| 28 | colour 320 x 240 (landscape) | P | 3 | 26 | [6120 classic](../../src/product-catalog/data/bb5/6120-classic-rm243/facts.yaml) `RM-243`, [6121 classic](../../src/product-catalog/data/bb5/6121-classic-rm308/facts.yaml) `RM-308`, [6124 classic](../../src/product-catalog/data/bb5/6124-classic-rm422/facts.yaml) `RM-422` |
| 29 | RAPIDO v1.1x | F | 5 | 31 | [5700 XpressMusic](../../src/product-catalog/data/bb5/5700-xpressmusic-rm230/facts.yaml) `RM-230`, [5700 XpressMusic](../../src/product-catalog/data/bb5/5700-xpressmusic-rm302/facts.yaml) `RM-302`, [6290](../../src/product-catalog/data/bb5/6290-rm176/facts.yaml) `RM-176`, [N76](../../src/product-catalog/data/bb5/n76-rm135/facts.yaml) `RM-135`, [N76](../../src/product-catalog/data/bb5/n76-rm149/facts.yaml) `RM-149` |
| 30 | GPS5300 / GPS5350 | P | 3 | 34 | [6110 Navigator](../../src/product-catalog/data/bb5/6110-navigator-rm122/facts.yaml) `RM-122`, [6263](../../src/product-catalog/data/bb5/6263-rm207/facts.yaml) `RM-207`, [6555](../../src/product-catalog/data/bb5/6555-rm289/facts.yaml) `RM-289` |
| 31 | a high-speed USB transceiver on ULPI (ISP1504 / ISP1704 / ISP1707) | P | 2 | 36 | [5320 XpressMusic](../../src/product-catalog/data/bb5/5320-xpressmusic-rm409/facts.yaml) `RM-409`, [5320 XpressMusic](../../src/product-catalog/data/bb5/5320-xpressmusic-rm417/facts.yaml) `RM-417` |
| 32 | TI DM299 / DM500 / DM501x ('Julie') | P | 1 | 37 | [6267](../../src/product-catalog/data/bb5/6267-rm210/facts.yaml) `RM-210` |
| 33 | LED controllers on I2C (LP5521, LP5522, LP5523, TCA6507) | P | 2 | 39 | [3600 slide](../../src/product-catalog/data/bb5/3600-slide-rm352/facts.yaml) `RM-352`, [7610 Supernova](../../src/product-catalog/data/bb5/7610-supernova-rm354/facts.yaml) `RM-354` |
| 34 | TEA5761 / TEA5760 FM receiver | P | 2 | 41 | [3120 classic](../../src/product-catalog/data/bb5/3120-classic-rm364/facts.yaml) `RM-364`, [3120 classic](../../src/product-catalog/data/bb5/3120-classic-rm365/facts.yaml) `RM-365` |
| 35 | TSL2563 ambient light sensor | P | 2 | 43 | [5610 XpressMusic](../../src/product-catalog/data/bb5/5610-xpressmusic-rm279/facts.yaml) `RM-279`, [6500 slide](../../src/product-catalog/data/bb5/6500-slide-rm240/facts.yaml) `RM-240` |
| 36 | HuginPM (PMB3280) | P | 3 | 46 | [3720 classic](../../src/product-catalog/data/bb5/3720-classic-rm518/facts.yaml) `RM-518`, [6303 classic](../../src/product-catalog/data/bb5/6303-classic-rm443/facts.yaml) `RM-443`, [7510 Supernova](../../src/product-catalog/data/bb5/7510-supernova-rm398/facts.yaml) `RM-398` |
| 37 | ST STLC4550 / STLC4560 WLAN with RF5924 | P | 2 | 48 | [E51](../../src/product-catalog/data/bb5/e51-rm244/facts.yaml) `RM-244`, [N81](../../src/product-catalog/data/bb5/n81-rm223/facts.yaml) `RM-223` |
| 38 | STV0986 camera processor | P | 4 | 52 | [E63](../../src/product-catalog/data/bb5/e63-rm437/facts.yaml) `RM-437`, [E71](../../src/product-catalog/data/bb5/e71-rm346/facts.yaml) `RM-346`, [E71](../../src/product-catalog/data/bb5/e71-rm357/facts.yaml) `RM-357`, [E71](../../src/product-catalog/data/bb5/e71-rm407/facts.yaml) `RM-407` |
| 39 | an accelerometer (LIS302DL, LIS3LV02DQ, ADXL340) | P | 4 | 56 | [6760 slide](../../src/product-catalog/data/bb5/6760-slide-rm573/facts.yaml) `RM-573`, [E66](../../src/product-catalog/data/bb5/e66-rm343/facts.yaml) `RM-343`, [E66](../../src/product-catalog/data/bb5/e66-rm345/facts.yaml) `RM-345`, [E66](../../src/product-catalog/data/bb5/e66-rm420/facts.yaml) `RM-420` |
| 40 | TSC2004 touch controller | P | 2 | 58 | [5230](../../src/product-catalog/data/bb5/5230-rm588/facts.yaml) `RM-588`, [5530 XpressMusic](../../src/product-catalog/data/bb5/5530-xpressmusic-rm504/facts.yaml) `RM-504` |

132 of those product types are still unfinished after these steps.

<!-- @generated end coverage-unlocks -->

### Where each kind of work lands

Every family, node and item that is modelled, reusable or still to write says where a model of it lands: `model` for
what runs today, `lands_in` for what is still to write. Each names its crate, except the `lands_in` of the `juno`
family and node and of the `elan` node, which says why there is none. An item that is `no-model`, `out-of-scope` or
`unknown` may say nothing. A crate named is in the workspace or designed (`src/emulator/data/designed-crates.yaml`).
`gen emulation --check` fails on any other.

Every kind of item but `driver` names the crate its items land in, and an item that lands elsewhere says so itself. An
item of the kind `driver` names its crate itself (`crate`). So each item is in exactly one row below.

The rules behind the table:

- A node crate per SoC line, not per die: `ngfxe-node-rap` serves every RAP die line with a SoC table each. A die of
  a line is a `SiliconRev` row. A block that differs is a revision in the line's IP crate.
- A PMIC crate per register-map lineage: a later chip the lineage's driver serves is a revision in it (VILMA in
  `ngfxe-pmic-retu`, BETTY in `ngfxe-pmic-tahvo`, Pearl in `ngfxe-pmic-gazoo`).
- `ngfxe-part-rf` is the cellular radio's ICs only. Every other radio (Bluetooth, WLAN, FM, GPS, NFC, DVB-H, an IrDA
  transceiver the software drives) is `ngfxe-part-wireless`, with a combined chip as one module.
- A DSP is a slot of its node, `<node id>.<agent>`, served by its megacell's subsystem (`ngfxe-subsys-lead3` for the
  Lead3).
- A processor beside the phone's own nodes (a camera DSP, a keyboard controller, a Bluetooth chip's core) is first a
  part model at its interface (`design:aux-nodes`), except the BCM2727B, which is only listed until the rest of BB5
  runs. Its row's `processor` says how it is modelled first.
- A link is a kind by mechanism in `ngfxe-links`. Its measured name (XBUS, MADI, SSI, FBUS) is a field.

<!-- @generated begin coverage-lands: `cargo xtask gen emulation` -->
| Lands in | The crate | Kinds whose items land there (items) | Items that land there on their own | Items |
|---|---|---|---|---:|
| `ngfxe-node-<...>` | in the workspace: `ngfxe-node-tiku`, `ngfxe-node-upp`, `ngfxe-node-wd2`; designed: `ngfxe-node-da250`, `ngfxe-node-mad`, `ngfxe-node-nomadik`, `ngfxe-node-omap1`, `ngfxe-node-omap2`, `ngfxe-node-rap` | `soc` 37, `block-table` 6 | — | 43 |
| `ngfxe-cpu-arm` | in the workspace | `core` 8 | — | 8 |
| `ngfxe-subsys-<...>` | in the workspace: `ngfxe-subsys-accline`, `ngfxe-subsys-lead3`, `ngfxe-subsys-radio` | `dsp` 8 | — | 8 |
| `ngfxe-links` | designed: design:architecture to 3.4; design:multi-node | `link` 4 | — | 4 |
| `ngfxe-pmic-<...>` | in the workspace: `ngfxe-pmic-uem`; designed: `ngfxe-pmic-aem`, `ngfxe-pmic-ccont`, `ngfxe-pmic-gazoo`, `ngfxe-pmic-menelaus`, `ngfxe-pmic-retu`, `ngfxe-pmic-tahvo`, `ngfxe-pmic-touareg` | `pmic` 18 | — | 18 |
| `ngfxe-part-power` | in the workspace | `power` 1, `light` 1, `battery` 18 | — | 20 |
| `ngfxe-part-rf` | in the workspace | `rf` 18, `rf-frontend` 0 | — | 18 |
| `ngfxe-part-mem` | in the workspace | `memory` 23, `card` 2 | — | 25 |
| `ngfxe-part-display` | in the workspace | `display` 25, `display-driver` 26 | `bcm2727b` (accelerator) | 52 |
| `ngfxe-part-camera` | in the workspace | `camera` 4, `accelerator` 7 | — | 11 |
| `ngfxe-part-wireless` | in the workspace | `bluetooth` 10, `fm` 5, `irda` 2, `gps` 1, `wlan` 7, `nfc` 1, `broadcast` 1 | `bt-driver-ollie` (driver), `bt-driver-lprf` (driver) | 29 |
| `ngfxe-part-usb` | designed: design:architecture; survey:tiku-wd2 | `usb` 3 | — | 3 |
| `ngfxe-part-audio` | in the workspace | `audio` 5 | — | 5 |
| `ngfxe-part-input` | in the workspace | `input` 6 | `hall-sensor` (sensor) | 7 |
| `ngfxe-part-sensor` | in the workspace | `sensor` 6 | — | 6 |
| `ngfxe-cpu-c54x` | designed: design:architecture; at the family's start | — | `c54x-mask-rom` (dsp) | 1 |
| `ngfxe-ip-omap` | designed: design:architecture; design:multi-node; survey:tiku-wd2 | — | `usb-w2fc` (usb) | 1 |
| `ngfxe-ip-tiku` | in the workspace | — | `accel-kasumi` (driver) | 1 |
| `ngfxe-ip-upp` | in the workspace | — | `uppcosto-radio` (rf) | 1 |
| `ngfxe-ip-wd2` | in the workspace | — | `cam-driver-ccp` (driver) | 1 |
| `ngfxe-node-da250` | designed: design:architecture; design:aux-nodes | — | `da250` (dsp) | 1 |
| `ngfxe-node-rap` | designed: design:architecture; at the family's start | — | `rap-ldsp` (dsp) | 1 |
| — | no model: nothing the software sees | — | `core-smps` (power), `pa-fem` (rf-frontend), `display-mono-640x200` (display), `usb-nut` (usb), `lm4855` (audio), `led-driver` (light) | 6 |
| — | out of the implementation scope | — | `bcm21351` (soc), `mad1` (soc), `mad4` (soc), `lead3-head-00b7` (dsp), `lead3-head-006b` (dsp), `lead3-head-006c` (dsp), `loviisa` (pmic), `cdma-rf` (rf), `tdma-rf` (rf), `ruim` (card), `gps-twl5001` (gps), `cafe` (audio) | 12 |
| — | unknown: not read well enough to place | — | `display-unread` (display) | 1 |
| **all** | | 29 kinds | | **283** |

The designed crates — what the plans name and the workspace does not hold yet (`designed-crates.yaml`); a crate leaves the list when it joins the workspace:

| Crate | What it will hold | Designed in | Named by |
|---|---|---|---|
| `ngfxe-cpu-c54x` | the C54x core: the MAD's DSP run from the person's dump of its mask ROM | design:architecture; at the family's start | 1 item |
| `ngfxe-factory-bb5` | the BB5 generation's lay procedures, a module per flash-algorithm token | design:architecture; design:factory | — |
| `ngfxe-factory-dct3` | the DCT-3 generation's lay | design:architecture; at the family's start | — |
| `ngfxe-factory-dct4` | the DCT-4 generation's lay procedures, a module per lay | design:architecture; design:factory | — |
| `ngfxe-factory-dct4-ape` | the lay of a DCT-4 application node: loader-driven, the DiskOnChip | design:architecture; design:factory, design:factory-inputs | — |
| `ngfxe-fmt-nand` | the translation layer of a NAND user disk | design:architecture; design:factory-inputs | — |
| `ngfxe-fmt-xsr` | the XSR translation layer of BB5's NAND and MuxOneNAND | design:architecture; design:factory-inputs | — |
| `ngfxe-ip-mad` | the MAD's system logic, modules by their measured names (CTSI, MCUIF, DSPIF, MFI, CODER, AccIF, SCU, UIF, SIMI, PUP, BUSC) | design:architecture; at the family's start | 1 family, 1 node, 3 items |
| `ngfxe-ip-nomadik` | ST's Nomadik blocks | design:architecture; with its node | 1 node, 2 items |
| `ngfxe-ip-omap` | TI's OMAP blocks for both OMAP lines, a module per block (W2FC, I2C, McBSP, the camera port, SSI) | design:architecture; design:multi-node; survey:tiku-wd2 | 2 nodes, 6 items |
| `ngfxe-ip-primecell` | ARM's PrimeCell blocks in the RAP dies | design:architecture; at the family's start | 1 family, 11 items |
| `ngfxe-ip-rap` | the RAP dies' own blocks | design:architecture; at the family's start | 1 family, 13 items |
| `ngfxe-isa-c54x` | the C54x instruction set, shared with the tools | design:architecture; at the family's start | 1 item |
| `ngfxe-links` | the links between two nodes of a machine: kinds by mechanism, the measured name a field | design:architecture to 3.4; design:multi-node | 1 kind, 4 items |
| `ngfxe-node-da250` | the TMS320DA250 auxiliary DSP's node, on ngfxe-cpu-c55x | design:architecture; design:aux-nodes | 1 node, 3 items |
| `ngfxe-node-mad` | the MAD SoC line's node | design:architecture; at the family's start | 1 family, 1 node, 4 items |
| `ngfxe-node-nomadik` | the Nomadik STn8815 application node | design:architecture; with its first phone | 1 node, 2 items |
| `ngfxe-node-omap1` | the OMAP1 application node: the OMAP1510 beside a UPP modem, HELEN3 (OMAP1710) beside a RAP modem | design:architecture; design:multi-node | 1 node, 8 items |
| `ngfxe-node-omap2` | the OMAP2420 application node | design:architecture; with its first phone | 1 node, 2 items |
| `ngfxe-node-rap` | the RAP SoC line's node: one crate, a SoC table per die line | design:architecture; at the family's start | 1 family, 1 node, 13 items |
| `ngfxe-part-usb` | USB device controllers, transceivers and ULPI PHYs | design:architecture; survey:tiku-wd2 | 1 kind, 3 items |
| `ngfxe-pmic-aem` | the AEM's register map, once it is read | design:architecture; with its phone (the 6650, the 7650) | 1 item |
| `ngfxe-pmic-ccont` | CCONT, DCT-3's power ASIC on the MAD's serial bus | design:architecture; at the family's start | 1 item |
| `ngfxe-pmic-gazoo` | the Gazoo lineage: Gazoo, and Pearl as its revision | design:architecture; at the family's start | 2 items |
| `ngfxe-pmic-menelaus` | Menelaus, the OMAP2420's power IC on its node's own I2C | design:architecture; with its node | 1 node, 2 items |
| `ngfxe-pmic-retu` | the Retu lineage: Retu, and VILMA, AVILMA and AVILMAS as its revisions | design:architecture; at the family's start | 2 items |
| `ngfxe-pmic-tahvo` | the Tahvo lineage: Tahvo, and BETTY as its revision | design:architecture; at the family's start | 2 items |
| `ngfxe-pmic-touareg` | Touareg, the Nomadik's power IC | design:architecture; with its node | 1 node, 2 items |
| `ngfxe-products-mad` | the MAD family's products | design:architecture; at the family's start, last in the order of the generations | 1 family |
| `ngfxe-products-rap` | the RAP family's products, one-node and two-node | design:architecture; design:family-skeleton, at BB5's start | 1 family |
| `ngfxe-xlat-c54x` | a C54x translator's front end, on demand | design:architecture | — |
<!-- @generated end coverage-lands -->
