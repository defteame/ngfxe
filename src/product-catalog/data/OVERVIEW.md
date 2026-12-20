<!-- SPDX-License-Identifier: MPL-2.0 -->

# The hardware overview

This page reads the catalog across its phones, one chip at a time. A product's folder and
[the catalog browser](../apps/ngfxe-catalog-browser/README.md) show one phone at a time; this page answers three
questions about all of them:

1. **What is in the libraries?** The product types of each generation and family, with the firmware and the documents
   behind them.
2. **What are they made of?** Every main ASIC, core, DSP arrangement, PMIC, RF IC, memory, display, camera, radio and
   smaller part the documents and the images name, with the phones that carry it.
3. **How do the parts combine?** Which nodes, main ASICs and PMICs make a board in each generation, which recipes repeat
   and which stand alone.

**How it is made.** `cargo catalog gen` writes the tables from [`hardware.yaml`](hardware.yaml), the hardware
inventory, and from every product's `facts.yaml` and `builds.yaml`; `cargo catalog check` fails on a stale table. The
prose between them is written by hand. An inventory item may be a class
([the schema](SCHEMA.md#the-hardware-list-and-the-hardware-inventory)); the single revisions, markings and order codes
are in the products' cells.

## 1. The libraries at a glance

The libraries are three collections of Nokia firmware packages — the DCT-4 line, BB5 and DCT-3 — with the service
documents of most of their phones. The firmware census (`census:dct4`, `census:bb5`, `census:dct3` in
[`sources.yaml`](sources.yaml)) opened every package of the DCT-4 library and of the DCT-3 collection and read every
software image it could. Of the BB5 library it read a subset whole, one to four packages of every other product type,
and the rest by its archives' names alone; each BB5 product type's `summary.depth` says which. The documents read are
the service manuals, parts lists and schematics.

A **product type** is what Nokia's type designator names (`RH-20` is the 6220). A **build** is one distinct software
image — a DCT-4 or DCT-3 MCU image, a BB5 core — however many packages carry it; a build that serves two product types
is listed under both.

<!-- @generated begin overview-glance: `cargo xtask catalog gen` -->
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

| Firmware | Product types |
|---|---:|
| builds read by the census | 403 |
| packages on its shelf, no build read | 17 |
| on a locked shelf | 30 |
| no firmware in the library | 17 |
<!-- @generated end overview-glance -->

Four things shape everything below:

- **DCT-4 is mostly one family**, the UPP phones.
- **BB5 is one family in every size**: all but five product types are on a RAP engine — the whole phone on most boards,
  the modem beside an application processor on the rest.
- **Firmware is missing mostly where the radio is CDMA**: the CDMA shelves are locked or hold packages the census
  cannot read, so most CDMA product types have documents and no build; a handful of GSM types the record counts have
  no package under the DCT-4 library's root; most BB5 product types are known from a sample of their packages.
- **Documents are deep**: most product types have a full service manual behind their cells, so a part named here is
  usually named by a parts list or a schematic's label — with its order code on DCT-3 and DCT-4, and mostly without on
  BB5, whose manuals print few.

The six families of main ASIC, and the processor nodes — each family's cellular node and the second processors that sit
beside one:

<!-- @generated begin overview-families: `cargo xtask catalog gen` -->
| Family | Generation | What it is | Product types | Example |
|---|---|---|---:|---|
| MAD (`mad`) | `dct3` | the MAD line, DCT-3's main ASIC (MAD2, MAD2PR1, MAD2WD1 for GSM; MAD1 for TDMA; MAD4 for CDMA): an ARM7TDMI-class MCU and a TI LEAD (C54x) DSP with its program in mask ROM and an uploaded part in the MCU image, COBBA and CCONT beside it | 40 | [2100](dct3/2100-nam2/facts.yaml) `NAM-2` |
| UPP (`upp`) | `dct4` | one die with an ARM7TDMI and a Lead3 DSP (UPP8M, UPP4M, UPP2M, UPPCosto), a UEM-class PMIC beside it | 180 | [30](dct4/30-tme3/facts.yaml) `TME-3` |
| WD2 (`wd2`) | `dct4` | the UPP_WD2 die: an ARM9-class core with an MMU and one Lead3 DSP, external SDRAM; the Series 60 phones | 14 | [3230](dct4/3230-rm51/facts.yaml) `RM-51` |
| TIKU (`tiku`) | `dct4` | the TIKU and TIKUEDGE dies: a TI925T and two Lead3 DSPs, external SDRAM and NAND | 28 | [6111](dct4/6111-rm82/facts.yaml) `RM-82` |
| RAP (`rap`) | `bb5` | the RAP line, BB5's cellular engine die (RAPGSM, RAP3G, RAP3GS and RAPS, RAPS2, RAPIDO, RAPIDO YAWE, RAPUYAMA): an ARM926- or ARM11-class core and a DSP whose program sits in a partition of its own, Retu and Tahvo, (A)VILMA and BETTY or one Gazoo or Pearl beside it; the only processor of a one-node phone, the modem of a two-node one | 199 | [2690](bb5/2690-rm635/facts.yaml) `RM-635` |
| Juno (`juno`) | `bb5` | the Juno die, a Broadcom baseband single chip (BCM21351 by the documents, a BCM21331 driver by the software) with the Loviisa power-management unit (BCM59036), shipped in BB5's containers with no DSP partition: five late Series 40 phones | 5 | [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586` |
| unknown | | no image and no document names the main ASIC | 1 | — |

| Node | Role | Generation | What it is | Product types | Its own processor | Example |
|---|---|---|---|---:|---|---|
| the UPP cellular node (`upp`) | cellular | `dct4` | the cellular engine of a UPP phone, and the cellular side of a two-node phone | 180 | — | [30](dct4/30-tme3/facts.yaml) `TME-3` |
| the WD2 node (`wd2`) | cellular | `dct4` | one die for the cellular software and Symbian | 14 | — | [3230](dct4/3230-rm51/facts.yaml) `RM-51` |
| the TIKU node (`tiku`) | cellular | `dct4` | one die with two DSPs | 28 | — | [6111](dct4/6111-rm82/facts.yaml) `RM-82` |
| the OMAP1 application node (`omap1`) | application | `dct4` `bb5` | the application processor of a two-node phone: an OMAP1510 beside a UPP cellular node (the Communicators and three other DCT-4 phones), a HELEN3 (OMAP1710) beside a RAP modem (the 6630 line, the N73, N80 and N92 lines) | 31 | — | [6620](dct4/6620-nhl12/facts.yaml) `NHL-12` |
| the DA250 auxiliary DSP node (`da250`) | auxiliary | `dct4` | a separate music DSP with its own image (the 3300, the N-Gage) | 3 | — | [3300](dct4/3300-nem1/facts.yaml) `NEM-1` |
| the RAP cellular node (`rap`) | cellular | `bb5` | the RAP engine: the whole phone on a one-node BB5 phone, the modem (CMT) on a two-node one | 199 | — | [2690](bb5/2690-rm635/facts.yaml) `RM-635` |
| the Juno single-chip node (`juno`) | cellular | `bb5` | the Juno baseband: the whole phone | 5 | — | [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586` |
| the OMAP2420 application node (`omap2`) | application | `bb5` | the application engine of the N93, N95, N82 and E90 lines beside a RAP modem, with the Menelaus power IC on its own I2C | 11 | — | [E90](bb5/e90-ra6/facts.yaml) `RA-6` |
| the Nomadik STn8815 application node (`nomadik`) | application | `bb5` | the application engine of the N96 beside a RAPIDO YAWE modem, with the Touareg power IC | 2 | — | [N96](bb5/n96-rm247/facts.yaml) `RM-247` |
| the MAD cellular node (`mad`) | cellular | `dct3` | the MAD engine of a DCT-3 phone | 40 | — | [2100](dct3/2100-nam2/facts.yaml) `NAM-2` |
| the 9110's Elan SC450 application node (`elan`) | application | `dct3` | the 9110 communicator's PDA side: an AMD Elan SC450 (an Am486-class core) with its own flash, DRAM and display, on a UART to the phone engine | 1 | x86; its program in-package; at a UART as FBUS, with MBUS, a power-on line and status lines; needed for the 9110's PDA display, keyboard and user interface | [9110](dct3/9110-rae2/facts.yaml) `RAE-2` |
| the 5510's UI module (MU4) (`mu4`) | auxiliary | `dct3` | the 5510's UI module MU4: an MSP430 microcontroller that scans the keyboard, routes audio and speaks FBUS to the phone engine, and a TI TMS320DA150 music DSP behind it, with their own memory | 1 | msp430; its program on-chip; at FBUS to the phone engine; needed for the 5510's keys and its music player | [5510](dct3/5510-npm5/facts.yaml) `NPM-5` |
<!-- @generated end overview-families -->

**When they came out.** Every product type records when Nokia announced it and when it first went on sale or began
shipping (`identity.announced`, `identity.released`; [`SCHEMA.md`](SCHEMA.md#a-date)), each as precisely as its source
gives it, with the source and the day it was read. A variant with no date of its own takes its model's, and the table
counts it in that year. Most announcements are Nokia's own press releases; the releases come from Nokia's shipping
releases and quarterly reports, the press, and a phone database where nothing better was found.

<!-- @generated begin overview-years: `cargo xtask catalog gen` -->
| Year | `dct3` announced | `dct3` released | `dct4` announced | `dct4` released | `bb5` announced | `bb5` released | all announced | all released |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1997 | 3 | — | — | — | — | — | 3 | — |
| 1998 | 8 | 9 | — | — | — | — | 8 | 9 |
| 1999 | 8 | 5 | — | — | — | — | 8 | 5 |
| 2000 | 6 | 3 | — | — | — | — | 6 | 3 |
| 2001 | 5 | 3 | 10 | 1 | — | — | 15 | 4 |
| 2002 | 3 | 2 | 28 | 16 | — | — | 31 | 18 |
| 2003 | — | 1 | 45 | 20 | — | — | 45 | 21 |
| 2004 | — | — | 38 | 42 | 1 | 1 | 39 | 43 |
| 2005 | — | — | 35 | 10 | 23 | 6 | 58 | 16 |
| 2006 | — | — | 15 | 12 | 29 | 33 | 44 | 45 |
| 2007 | — | — | 13 | 13 | 45 | 44 | 58 | 57 |
| 2008 | — | — | 23 | 13 | 43 | 40 | 66 | 53 |
| 2009 | — | — | 5 | 11 | 39 | 37 | 44 | 48 |
| 2010 | — | — | — | 2 | 22 | 25 | 22 | 27 |
| 2011 | — | — | — | — | 2 | 5 | 2 | 5 |
| no date found | 7 | 17 | 11 | 83 | — | 13 | 18 | 113 |
<!-- @generated end overview-years -->

## 2. Every chip and part, class by class

In plain words first, DCT-4 before the others:

- **Main ASICs.** One die carries the processor, the DSP and the digital blocks (timers, serial buses, the keypad,
  display and SIM interfaces). The UPP comes in sizes named for its internal RAM — UPP8M, UPP4M, UPP2M — and in
  revisions. The late low-end phones carry UPP8M v6.x, the cheapest ones UPPCosto, a UPP with most of the radio on the
  die. WD2 is a UPP with a second, larger half for Symbian; TIKU has two DSPs; the OMAP1510 is an application processor
  beside a UPP in the Communicators and three other phones.
- **Cores.** The UPP's processor is an ARM7TDMI without a memory-management unit, as far as the builds show for most
  product types. TIKU's and the OMAP's is TI's ARM925T. WD2's is ARM9-class, and its boot code comes in two generations.
  What the builds of the first UPP8M phones and of the CDMA phones do with coprocessor 15 is open: see section 3.
- **DSPs.** Every phone has a Lead3 DSP for the radio and the audio, its program part of the phone's software image;
  TIKU has two. The 3300 and the N-Gage add a music DSP whose image ships as a file of its own.
- **PMICs.** The UEM family supplies the voltages, charges the battery, holds the audio codec, the A/D converter, the
  SIM level shifters and the real-time clock, and talks to the main ASIC over the CBUS and DBUS serial buses. UEMCLite
  is the reduced PMIC of the low-end line, printed LITTI and Liteplus on some sheets.
- **Gauges and supplies.** ZOCUS is a battery-current gauge on CBUS that TIKU, WD2 and the two-node phones carry.
  Discrete regulators and DC/DC converters have at most an enable pin.
- **RF ICs.** One chip per generation of phone: Hagar on the first UPP8M phones; Helgo and Helga on the 7210 and 6220
  lines and Helgo85/86 on the EDGE phones; Mjoelner on the Series 30 line and the first Series 60 phones; Hugin+ on the
  late low-end line. The MCU and the DSP program them over a serial bus; the power amplifiers and front-end modules
  behind them are analogue.
- **Memory.** NOR flash holds the software; RAM is inside the UPP, with a small SRAM or PSRAM beside it in a combo
  package. TIKU, WD2 and the OMAP side add SDRAM; TIKU and the later phones add NAND for the user's files; the
  Communicators carry a DiskOnChip.
- **Displays** are classed by raster. The display drivers a build names (section 3) are the better evidence of the
  controller: a build carries several and picks one by what the panel answers. The UPP drives its panel over a 9-bit
  serial link; TIKU and WD2 drive theirs over an 8-bit parallel interface.
- **Cameras.** A sensor module behind an accelerator chip that compresses to JPEG (the STV0900, then the STV0975 and
  others), or a raw sensor on TIKU's and WD2's compact camera port.
- **Bluetooth, FM, IrDA, USB.** Bluetooth is a module on a UART with PCM audio lines, of half a dozen makes. FM is the
  TEA5767 and its successors. IrDA transceivers are passive to the software. USB is a controller of its own on WD2 and
  a block of the SoC on TIKU, behind a transceiver on the board.
- **The rest.** Speaker amplifiers and LED drivers are analogue; a Hall sensor is a switch state; the 5140 has a
  compass converter (MagIC) and a thermometer. The Communicators' keyboard has its own controller, the fold-out
  keyboards a microcontroller in the flip, and three phones a touch controller.

**BB5**, in the same order:

- **Engines.** The RAP line is BB5's cellular engine: one die with the processor, one DSP and the digital blocks, in the
  generations the documents name — RAPGSM, RAP3G, RAP3GS, RAPS, RAPS2, RAPIDO, RAPIDO YAWE (a RAPIDO with the WCDMA
  logic stacked on) and RAPUYAMA. **The die line does not say how many processors a phone has**: RAP3GS and RAPIDO YAWE
  are the only processor of some phones and the modem of others. The board decides.
- **Application processors.** Where there is a second node it runs Symbian and owns the display, the key matrix, the
  cameras, the card or mass memory, the USB function and the Bluetooth UART; the RAP keeps the radio, the SIM, CBUS with
  the energy-management ASICs (so the codec, charging, lights and vibra), the FM and GPS receivers and the service bus.
  That split is the same on every two-node phone read. There are three lines of application processor: HELEN3
  (OMAP1710), the OMAP2420 with its own power IC Menelaus, and on the N96 the Nomadik STn8815 with Touareg. The
  Symbian^3 phones are one-node phones on RAPUYAMA with a Broadcom multimedia processor that owns the display and the
  cameras.
- **The link between the two nodes is drawn.** Every two-node phone read has the same eight wires between the RAP's
  general-purpose pins and the application processor's modem pins — flag, ready, data and wake in each direction —
  beside the reset from the modem's PMIC to both processors, a 19.2 MHz system clock the RAP gives the application
  processor on its request, the sleep clock and a sleep line back. The modem is the master of power-up and of the clock;
  the application processor has no oscillator. It is one design from the 6630 to the N96. What runs on the wires no
  document names.
- **Cores and DSPs.** The documents name an ARM926 with a Lead3-class DSP for RAPGSM and an ARM1136 with a level-2 cache
  for RAPIDO; for RAP3G, RAP3GS and RAPS they name neither. The images sort every build read into two classes by what
  the code does with the system-control coprocessor — an ARM926 class and an ARM11 class — and the DSP's program is a
  partition of its own, one a build. HELEN3 has a C55x DSP of its own beside its ARM926.
- **Energy management.** Four arrangements in turn: Retu with Tahvo; VILMA (or AVILMA, a VILMA with a second die stacked
  on it) with BETTY; the same pair with a discrete core regulator on the RAPIDO engines; and one ASIC in place of two,
  Gazoo or Pearl, on RAPS2 and RAPUYAMA. All sit on the RAP's CBUS, for which the application processors have no pins.
  They are **three register-map lineages**: the software drives VILMA and BETTY with Retu's and Tahvo's drivers and
  Pearl with Gazoo's, so the later chips are revisions of those three as far as the drivers read; the whole map is
  supposed.
- **Memory and media.** Three ways to boot: NOR on the cellular engine, with SDRAM and later DDR, discrete, in a combo
  package or stacked on the RAP; on a two-node phone also the application processor's own NAND or MuxOneNAND with its
  DDR; and on the later one-node phones MuxOneNAND or NAND as the only memory, no NOR. Mass memory behind an MMC host is
  a card, a soldered eMMC or, on the N91, a hard disk — what sits on the port is a property of the product type, not of
  the board design.
- **The rest.** A camera processor with its own program between the sensor and the host on most phones with a larger
  camera; display bridges for panels without frame memory; wireless LAN, GPS, FM transmitters, accelerometers, light
  sensors and touch controllers on the RAPIDO phones' I2C and SPI buses; high-speed USB through a ULPI transceiver. The
  five **Juno** phones are a single-chip baseband of another maker with its own power-management unit, Loviisa, in BB5's
  containers, with no DSP partition.

**DCT-3**:

- **Main ASICs.** MAD is one die with an ARM MCU, a TI C54x-class DSP and the system logic. MAD2 is the two-board GSM
  phones', with a parallel COBBA; MAD2PR1 the first one-board phones', with a serial COBBA (the 3210 and the 7110, whose
  manuals print "DCT3.5"); MAD2WD1 the later one-board phones', with the HAGAR radio. MAD1 is the TDMA phones' and MAD4
  the CDMA phones'.
- **Core and DSP.** The MCU is of the ARM7TDMI class by its code (ARMv4T, big-endian, no memory-management unit). The
  DSP's program is a mask ROM inside the MAD, which no package holds; every MCU image carries one run of C54x code,
  which the MCU loads into the DSP's RAM through a shared memory window.
- **Companions.** CCONT is the power ASIC — regulators, the SIM interface, the real-time clock, the watchdog, the A/D
  converter — and COBBA the audio codec with the radio's converters. CCONT and the display's driver share one serial bus
  of the MAD, a chip select each; there is no CBUS and no DBUS.
- **Memory.** NOR flash at one base address, the language packs above the MCU image, an SRAM, and for the data that must
  survive, a serial EEPROM on the earlier phones or an area of the flash on the later ones.
- **Second processors.** Two product types have one: the 9110 communicator's PDA side, an x86-class system chip with its
  own memory and display, and the 5510's music module, a music DSP and a microcontroller. Each talks to the phone engine
  over a serial link.

In the tables, *Carried by* links four product types and counts the rest (the whole list is the item's `products` in
[`hardware.yaml`](hardware.yaml)).

<!-- @generated begin overview-hardware: `cargo xtask catalog gen` -->

### Main ASICs and application processors

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| UPP8M v2.x | `dct4` | UPP8M V2.2, UPP8M V2.6, UPP8M V2.6/2.10, UPP8M v2.1A, UPP8M v2.4 | 4370873, 4370931, 4377021 | the UPP8M die, revisions 2.1A to 2.10: ARM7TDMI and Lead3 on one die, 8 Mbit of internal RAM | 40 | — | [30](dct4/30-tme3/facts.yaml) `TME-3`, [32](dct4/32-dtx3/facts.yaml) `DTX-3`, [616](dct4/616-rv1/facts.yaml) `RV-1`, [2270](dct4/2270-rh3p/facts.yaml) `RH-3P` and 36 more |
| UPP8M v3.x | `dct4` | UPP8M V3.5, UPP8M v3.01B2, UPP8Mv3 | 4377009, 4375019, 4371105 | the UPP8M die, revisions 3.01 to 3.5 | 25 | — | [2112](dct4/2112-rh57/facts.yaml) `RH-57`, [3100b](dct4/3100b-rh50/facts.yaml) `RH-50`, [3105](dct4/3105-rh48/facts.yaml) `RH-48`, [3108](dct4/3108-rh6/facts.yaml) `RH-6` and 21 more |
| UPP8M v1.x | `dct4` | UPP8M V1.1, UPP8M v1.4 | 4370815 | the first UPP8M die, revisions 1.1 and 1.4 (the 8310, 3510 and 6310i lines) — the census finds an MMU set-up through coprocessor 15 in every build of some of these product types (census:dct4 core): the core is the item upp-core-with-mmu-setup | 14 | — | [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1`, [3510](dct4/3510-nhm8/facts.yaml) `NHM-8`, [3590](dct4/3590-npm8/facts.yaml) `NPM-8` and 10 more |
| UPP8M v4.x | `dct4` | UPP8M V4.1E, UPP8M V4.2E, UPP8M v4.2/4.3/4.31 | 4377017, 4377013, 4377011 | the UPP8M die, revisions 4.1 to 4.31 | 26 | — | [2115i](dct4/2115i-rh66/facts.yaml) `RH-66`, [2118](dct4/2118-rh77/facts.yaml) `RH-77`, [2125](dct4/2125-rh71/facts.yaml) `RH-71`, [2366i](dct4/2366i-rm155/facts.yaml) `RM-155` and 22 more |
| UPP8M v6.x | `dct4` | UPP8M v6.4, UPP8M v6.11, UPP8M_V6.11_PROD | 4377228, 4377463 | the UPP8M die, revisions 6.4 and 6.11 (the parts lists print "new security mode"); Series 40 phones of 2006 and later — their builds carry a region table that names no hardware rows (census:dct4 block table) | 32 | — | [1680 classic](dct4/1680-classic-rm394/facts.yaml) `RM-394`, [1680 classic](dct4/1680-classic-rm395/facts.yaml) `RM-395`, [1680 classic](dct4/1680-classic-rm490/facts.yaml) `RM-490`, [1681 classic](dct4/1681-classic-rh118/facts.yaml) `RH-118` and 28 more |
| UPP v2.3 / v2.4 (UPP4M v2) | `dct4` | UPP V2.3, UPP4M V2.4, UPPv4M | 4370811 | the die the first CDMA and TDMA phones carry, printed "UPP V2.3", "UPP4M V2.4" and "UPPv4M": 4 Mbit of internal RAM | 8 | — | [1220](dct4/1220-nkc1/facts.yaml) `NKC-1`, [2220](dct4/2220-rh40/facts.yaml) `RH-40`, [2220](dct4/2220-rh42/facts.yaml) `RH-42`, [2260](dct4/2260-rh39/facts.yaml) `RH-39` and 4 more |
| UPP4M v3 | `dct4` | UPP4M v3, UPP4Mv3 |  | the UPP4M die, revision 3 | 10 | — | [2255](dct4/2255-rm97/facts.yaml) `RM-97`, [2610](dct4/2610-rh86/facts.yaml) `RH-86`, [2610](dct4/2610-rh87/facts.yaml) `RH-87`, [2626](dct4/2626-rm291/facts.yaml) `RM-291` and 6 more |
| UPP4M v4.3 | `dct4` | UPP4M V4.3 |  | the UPP4M die, revision 4.3 | 3 | — | [2610](dct4/2610-rh86/facts.yaml) `RH-86`, [2610](dct4/2610-rh87/facts.yaml) `RH-87`, [2626](dct4/2626-rm291/facts.yaml) `RM-291` |
| UPP2M v1.0 | `dct4` | UPP2M V1.0 | 4377005 | the UPP2M die, revision 1.0: 2 Mbit of internal RAM (the 1100 line) | 5 | — | [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1100](dct4/1100-rh36/facts.yaml) `RH-36`, [1100](dct4/1100-rh38/facts.yaml) `RH-38`, [2300](dct4/2300-rm4/facts.yaml) `RM-4` and 1 more |
| UPP2M v2.x | `dct4` | UPP2M v2, UPP2M_V2.0_10X10 |  | the UPP2M die, revisions 2.0 and 2.01 | 12 | — | [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1100](dct4/1100-rh36/facts.yaml) `RH-36`, [1100](dct4/1100-rh38/facts.yaml) `RH-38`, [1110](dct4/1110-rh69/facts.yaml) `RH-69` and 8 more |
| UPPCosto v1.3 | `dct4` | UPPCOSTO_V1.3A_PROD_UMC12A, UPPCosto V1.3a | 4377438 | a digital and RF ASIC in one package: the UPP with most of the radio (DRP2) inside (the 1200 line) | 8 | — | [1112](dct4/1112-rh94/facts.yaml) `RH-94`, [1112](dct4/1112-rh95/facts.yaml) `RH-95`, [1200](dct4/1200-rh99/facts.yaml) `RH-99`, [1200b](dct4/1200b-rh100/facts.yaml) `RH-100` and 4 more |
| the die behind ASIC id 2293 | `dct4` |  |  | the die of the 1202, 1661, 1662 and 5030: no document read names it; their images are of the DCT-4 image platform, accept the ASIC id 2293 alone and carry the 25-row UPP block table | 4 | — | [1202](dct4/1202-rh112/facts.yaml) `RH-112`, [1661](dct4/1661-rh121/facts.yaml) `RH-121`, [1662](dct4/1662-rh122/facts.yaml) `RH-122`, [5030](dct4/5030-rm524/facts.yaml) `RM-524` |
| a UPP die no document read names | `dct4` |  |  | product types whose images are of the DCT-4 image platform and whose documents, where any were read, do not name the die revision | 11 | — | [31](dct4/31-tme4/facts.yaml) `TME-4`, [810](dct4/810-tfe4r/facts.yaml) `TFE-4R`, [1101](dct4/1101-rh75/facts.yaml) `RH-75`, [1260](dct4/1260-nkw1/facts.yaml) `NKW-1` and 7 more |
| UPP_WD2 v2.x | `dct4` | UPP_WD2-V2.4, UPP_WD2 v2.2/2.3 | 4370943 | the WD2 die, revisions 2.2 to 2.4: an ARM9-class core and a Lead3 on one die (the first Series 60 phones) | 5 | — | [3600](dct4/3600-nhm10/facts.yaml) `NHM-10`, [3650](dct4/3650-nhl8/facts.yaml) `NHL-8`, [6600](dct4/6600-nhl10/facts.yaml) `NHL-10`, [7650](dct4/7650-nhl2na/facts.yaml) `NHL-2NA` and 1 more |
| UPP_WD2 v3.2 | `dct4` | UPP_WD2 v3.2E | 4377007 | the WD2 die, revisions 3.2 and 3.2E (the 6600, 7610, 6670, 6260, 3230) | 10 | — | [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [3650](dct4/3650-nhl8/facts.yaml) `NHL-8`, [6260](dct4/6260-rm25/facts.yaml) `RM-25`, [6600](dct4/6600-nhl10/facts.yaml) `NHL-10` and 6 more |
| TIKUEDGE v1.x | `dct4` | TIKUEDGE 1.1, TIKUEDGE v1.11, TikuEDGE (TESP) v1.11 | 4375107 | the TIKU die for GSM and EDGE, revisions 1.1 and 1.11 (also printed TESP): a TI925T core and two Lead3 DSPs — the 6230's die is TIKUEDGE v1.11, answering 0x1052, its marking's short form TIKUEDGE 1.1: one ordered part, code 4375107, printed both ways | 19 | — | [3152](dct4/3152-rm61/facts.yaml) `RM-61`, [3155](dct4/3155-rm41/facts.yaml) `RM-41`, [6111](dct4/6111-rm82/facts.yaml) `RM-82`, [6170](dct4/6170-rm47/facts.yaml) `RM-47` and 15 more |
| TIKUEDGE v2.0 | `dct4` | TIKUEDGE v2.0, TikuEDGE (TESP) v2S |  | the later TIKU die, revision 2.0 (also printed TESP v2S) | 7 | — | [2865](dct4/2865-rm193/facts.yaml) `RM-193`, [6111](dct4/6111-rm82/facts.yaml) `RM-82`, [6230i](dct4/6230i-rm72/facts.yaml) `RM-72`, [6230i](dct4/6230i-rm73/facts.yaml) `RM-73` and 3 more |
| TIKU v1.2x (WCDMA) | `dct4` | TIKU_1.22 | 4370939 | the TIKU die of the three WCDMA phones (6650, 6651, 7600), revisions 1.21 to 1.23 | 3 | — | [6650](dct4/6650-nhm1/facts.yaml) `NHM-1`, [6651](dct4/6651-nmm1/facts.yaml) `NMM-1`, [7600](dct4/7600-nmm3/facts.yaml) `NMM-3` |
| OMAP1510 (HELEN) | `dct4` | HELEN V1 OMAP1510, HELEN1_V1 OMAP1510J | 4371703 | the application processor of the two-node phones (6620, 7710, 9300, 9300i, 9500): a TI925T and a C55x DSP beside the cellular UPP | 7 | — | [6620](dct4/6620-nhl12/facts.yaml) `NHL-12`, [7710](dct4/7710-rm12/facts.yaml) `RM-12`, [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4` and 3 more |
| StUF (stacked UPP + flash) | `dct4` | STUF UPP+FLASH V11.2E |  | the 9300's cellular package: a UPP8M v4.2 die and a 64 Mbit flash die in one package | 3 | — | [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4`, [9300i](dct4/9300i-ra8/facts.yaml) `RA-8` |
| RAPGSM v1.1 | `bb5` | RAPGSM_V1.1PA, RAPGSM |  | the GSM/EDGE RAP die of the first one-node BB5 phones (Series 40 and the 3250, 5500, E50, E62) | 32 | — | [3109 classic](bb5/3109-classic-rm274/facts.yaml) `RM-274`, [3110 classic](bb5/3110-classic-rm237/facts.yaml) `RM-237`, [3250](bb5/3250-rm38/facts.yaml) `RM-38`, [3500 classic](bb5/3500-classic-rm272/facts.yaml) `RM-272` and 28 more |
| RAP3G v2.x | `bb5` | RAP3G V2.1E-PA, RAP3G V2.11, RAP3G V2.20E-PA, RAP V2.21E-PA | 4377061 | the first WCDMA RAP die (V2.1E, V2.11, V2.20E, V2.21E): the modem of the 6630 line's two-node phones | 17 | — | [6280](bb5/6280-rm78/facts.yaml) `RM-78`, [6282](bb5/6282-rm79/facts.yaml) `RM-79`, [6288](bb5/6288-rm268/facts.yaml) `RM-268`, [6630](bb5/6630-rm1/facts.yaml) `RM-1` and 13 more |
| RAP3G v3.0 | `bb5` | RAP3G v3.0E |  | the RAP3G die of the one-node Series 40 WCDMA phones (6151, 6233, 6234, 6280) | 5 | — | [6151](bb5/6151-rm200/facts.yaml) `RM-200`, [6233](bb5/6233-rm145/facts.yaml) `RM-145`, [6234](bb5/6234-rm123/facts.yaml) `RM-123`, [6280](bb5/6280-rm78/facts.yaml) `RM-78` and 1 more |
| RAP3GS v2.0 | `bb5` | RAP3GS V2.0E-PA, CEBBO2P RAP3GS PA 128+128 |  | the RAP3GS die (V2.0E): the modem of the N73, N80, N92, N93 lines, the only processor of the 8800 Arte and of most RAP3GS Series 40 phones | 32 | — | [3120 classic](bb5/3120-classic-rm364/facts.yaml) `RM-364`, [3120 classic](bb5/3120-classic-rm365/facts.yaml) `RM-365`, [3120 classic](bb5/3120-classic-rm366/facts.yaml) `RM-366`, [3555](bb5/3555-rm257/facts.yaml) `RM-257` and 28 more |
| RAP3GS v3.02 | `bb5` | RAP3GS V3.02 |  | a newer RAP3GS die on the 6600 fold, 6600 slide and 6600i slide | 3 | — | [6600 fold](bb5/6600-fold-rm325/facts.yaml) `RM-325`, [6600 slide](bb5/6600-slide-rm414/facts.yaml) `RM-414`, [6600i slide](bb5/6600i-slide-rm570/facts.yaml) `RM-570` |
| RAPS v3.0x | `bb5` | RAPS V3.01E-PA, RAPS V3.03-PA | 4377158 | the GSM-only RAPS die (V3.01E, V3.03): Series 40 phones and the N73 RM-132 | 18 | — | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2700 classic](bb5/2700-classic-rm561/facts.yaml) `RM-561`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578`, [2730 classic](bb5/2730-classic-rm579/facts.yaml) `RM-579` and 14 more |
| RAPS2 / RAP3GS2 v4 | `bb5` | RAPS2_V4.1, RAP3GS2 v4.12 |  | the RAPS2 die (GSM) and its WCDMA twin RAP3GS2 v4.x: later Series 40 phones booting from MuxOneNAND | 9 | — | [3710 fold](bb5/3710-fold-rm509/facts.yaml) `RM-509`, [3710 fold](bb5/3710-fold-rm510/facts.yaml) `RM-510`, [5330 XpressMusic](bb5/5330-xpressmusic-rm615/facts.yaml) `RM-615`, [6303i classic](bb5/6303i-classic-rm638/facts.yaml) `RM-638` and 5 more |
| RAPIDO v1.1x | `bb5` | RAPIDO V1.11, RAPIDO V1.12, Rapido 2G |  | the RAPIDO die without the YAWE stack: an ARM1136 class core with a level-2 cache by the E71 manual, the one-node S60 phones on NAND (5700, N76, N81, 6290, E63, 5530) | 9 | — | [5530 XpressMusic](bb5/5530-xpressmusic-rm504/facts.yaml) `RM-504`, [5700 XpressMusic](bb5/5700-xpressmusic-rm230/facts.yaml) `RM-230`, [5700 XpressMusic](bb5/5700-xpressmusic-rm302/facts.yaml) `RM-302`, [6290](bb5/6290-rm176/facts.yaml) `RM-176` and 5 more |
| RAPIDO YAWE v1.1x | `bb5` | RAPIDOYAWE V1.11, V1.12, V1.13, V1.15G, RAPIDO_2G_V1.11 | 4377476, 4377375 | the RAPIDO die with the YAWE HSDPA stack (V1.11 to V1.15G): the modem of the N95, N82, E90 and N96, the only processor of the E71, N78, N79, N85, N86, 5800 and N97 classes | 45 | — | [5230](bb5/5230-rm588/facts.yaml) `RM-588`, [5320 XpressMusic](bb5/5320-xpressmusic-rm409/facts.yaml) `RM-409`, [5320 XpressMusic](bb5/5320-xpressmusic-rm416/facts.yaml) `RM-416`, [5320 XpressMusic](bb5/5320-xpressmusic-rm417/facts.yaml) `RM-417` and 41 more |
| RAPUYAMA v1.1x | `bb5` | RAPU, RAPUYAMA v1.11, RAPUYAMA v1.13 |  | the last RAP die ('BB5.44', RAPU): an ARM1176 class core by the C5-03's design diagram, memory stacked on it, one Gazoo or Pearl beside it; S60 3rd FP2, 5th, Symbian^3 and late Series 40 | 28 | — | [5630 XpressMusic](bb5/5630-xpressmusic-rm431/facts.yaml) `RM-431`, [6260 slide](bb5/6260-slide-rm368/facts.yaml) `RM-368`, [6700 classic](bb5/6700-classic-rm470/facts.yaml) `RM-470`, [6700 slide](bb5/6700-slide-rm576/facts.yaml) `RM-576` and 24 more |
| a RAP die no document names | `bb5` |  |  | the engine of a BB5 product type whose documents name no die (or only by supposition) | 3 | — | [5250](bb5/5250-rm684/facts.yaml) `RM-684`, [C3-01](bb5/c3-01-rm776/facts.yaml) `RM-776`, [X3-02](bb5/x3-02-rm775/facts.yaml) `RM-775` |
| Juno (Broadcom BCM21351) | `bb5` | BCM21351, BCM21331 (the driver file hw_brcm_21331.c) |  | the single chip of five late Series 40 phones: D2800 'Juno', a Broadcom BCM21351, by the documents; the software's one hardware driver file is named for a BCM21331 — the die of the juno family | 5 | — | [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586`, [7020](bb5/7020-rm497/facts.yaml) `RM-497`, [C3-00](bb5/c3-00-rm614/facts.yaml) `RM-614`, [X2-00](bb5/x2-00-rm618/facts.yaml) `RM-618` and 1 more |
| HELEN3 (OMAP1710) | `bb5` | HELEN3 PS1.1E, HELEN3 PS2.0 N3, OMAP1710, HELEN2ES2.0 (a parts list), OMAP3.3 | 4377049 | the application engine of the 6630 line and the N73, N80, N92 lines: an ARM926EJ and a TMS320C55x DSP ('OMAP3.3') by the documents | 24 | — | [6630](bb5/6630-rm1/facts.yaml) `RM-1`, [6680](bb5/6680-rm36/facts.yaml) `RM-36`, [6681](bb5/6681-rm57/facts.yaml) `RM-57`, [6682](bb5/6682-rm58/facts.yaml) `RM-58` and 20 more |
| OMAP2420 | `bb5` | OMAP2420POP ES HS2.1.1, PS2.2 N1 | 4373477 | the application engine of the N93, N95, N82 and E90 lines, package on package with its memory, with the Menelaus power IC | 11 | — | [E90](bb5/e90-ra6/facts.yaml) `RA-6`, [N82](bb5/n82-rm313/facts.yaml) `RM-313`, [N93](bb5/n93-rm55/facts.yaml) `RM-55`, [N93](bb5/n93-rm153/facts.yaml) `RM-153` and 7 more |
| Nomadik STn8815 | `bb5` | STn8815S22, Nomadik 1.5 | 4377423 | the N96's application engine (Nomadik 1.5 STn8815S22) with the Touareg power IC; its NAND and DDR inside its package | 2 | — | [N96](bb5/n96-rm247/facts.yaml) `RM-247`, [N96](bb5/n96-rm472/facts.yaml) `RM-472` |
| MAD2 (rom3, rom4) | `dct3` | Mad2 rom3 f711604, rom4 F711512, rom4 v14 f721727, rom4 v25, rom4 v27 f731929h | 4370279, 4370385, 4370383, 4370415, 4370421, 4370551 | the two-board DCT-3 GSM phones' ASIC: an ARM RISC MCU, a TI LEAD DSP with 68 kW mask ROM (rom4), system logic; COBBA_GJ on a parallel bus | 11 | — | [5110](dct3/5110-nse1/facts.yaml) `NSE-1`, [5110i](dct3/5110i-nse2/facts.yaml) `NSE-2`, [5130](dct3/5130-nsk1/facts.yaml) `NSK-1`, [5190](dct3/5190-nsb1/facts.yaml) `NSB-1` and 7 more |
| MAD2PR1 | `dct3` | MAD2PR1 v5, MAD2PR1 v9 | 4370489, 4370591 | a modified MAD2 in 144 pins ('DCT3.5' by its manuals): the 3210 and 7110, a serial COBBA_GJP | 2 | — | [3210](dct3/3210-nse8/facts.yaml) `NSE-8`, [7110](dct3/7110-nse5/facts.yaml) `NSE-5` |
| MAD2WD1 | `dct3` | MAD2WD1 v9, v18 rom5, v16 rom6, v16A | 4370593, 4370677, 4370687, 4370803 | the one-board DCT-3 GSM phones' ASIC (2000 to 2003): 16 kW DSP RAM and 80 kW ROM, HAGAR's 26 MHz, the EEPROM emulated in flash | 17 | — | [2100](dct3/2100-nam2/facts.yaml) `NAM-2`, [3310](dct3/3310-nhm5/facts.yaml) `NHM-5`, [3330](dct3/3330-nhm6/facts.yaml) `NHM-6`, [3350](dct3/3350-nhm9/facts.yaml) `NHM-9` and 13 more |
| MAD1 | `dct3` | Mad1 rom2, Mad1 v18 rom6 | 4370249, 4370557 | the TDMA/AMPS phones' MAD (5120, 6120) | 2 | — | [5120](dct3/5120-nsc1/facts.yaml) `NSC-1`, [6120](dct3/6120-nsc3/facts.yaml) `NSC-3` |
| MAD4 | `dct3` | Mad4 rom2, MAD4 V14 | 4370521, 4370625 | the CDMA phones' MAD (5170, 5180, 5185, 8270) with the CAFE front end | 6 | — | [5170](dct3/5170-nsd1fx/facts.yaml) `NSD-1FX`, [5170i](dct3/5170i-nsd1fw/facts.yaml) `NSD-1FW`, [5180](dct3/5180-nsd1gx/facts.yaml) `NSD-1GX`, [5180i](dct3/5180i-nsd1gw/facts.yaml) `NSD-1GW` and 2 more |

### ARM cores

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| ARM7TDMI, big-endian, no MMU | `dct3` `dct4` |  |  | the MCU core of the UPP dies and of DCT-3's MAD dies: ARMv4T, no system-control coprocessor in use (the builds set up no MMU) | 147 | — | [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1100](dct4/1100-rh36/facts.yaml) `RH-36`, [1100](dct4/1100-rh38/facts.yaml) `RH-38`, [1101](dct4/1101-rh75/facts.yaml) `RH-75` and 143 more |
| the core of the UPP builds that set up an MMU | `dct4` |  |  | twenty-five UPP product types whose every build sets up an MMU through coprocessor 15 (25 operations, the same in all but the 6360's, whose builds count 39 to 51); what core runs that code, and whether it is reached, is not read — prior work lists these phones as ARM7TDMI; census:dct4 core, against prior work | 26 | — | [30](dct4/30-tme3/facts.yaml) `TME-3`, [31](dct4/31-tme4/facts.yaml) `TME-4`, [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1` and 22 more |
| TI925T (ARM925T, ARMv4T) | `dct4` |  |  | the MCU core of TIKU and of the OMAP1510: an MMU, caches and TI's configuration registers in coprocessor 15 | 26 | — | [6111](dct4/6111-rm82/facts.yaml) `RM-82`, [6170](dct4/6170-rm47/facts.yaml) `RM-47`, [6170](dct4/6170-rm85/facts.yaml) `RM-85`, [6170b](dct4/6170b-rm48/facts.yaml) `RM-48` and 22 more |
| the ARM9-class core of the first WD2 cores | `dct4` |  |  | the boot code of six WD2 product types loads fixed control values (0x1272, 0x127F) and tests no id register | 6 | — | [3600](dct4/3600-nhm10/facts.yaml) `NHM-10`, [3650](dct4/3650-nhl8/facts.yaml) `NHL-8`, [7650](dct4/7650-nhl2na/facts.yaml) `NHL-2NA`, [N-Gage](dct4/n-gage-nem4/facts.yaml) `NEM-4` and 2 more |
| the ARM9-class core of the later WD2 cores (part number 0x926 tested) | `dct4` |  |  | the boot code of eight WD2 product types reads the main id register and tests its part number for 0x926, an ARM926EJ-S (the census records the test's subtrahend, 0x920): one image for two cores; UPP_WD2 v3.2E carries the other, TI's 915T, by the main id read on one RH-51 | 8 | — | [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [6260](dct4/6260-rm25/facts.yaml) `RM-25`, [6600](dct4/6600-nhl10/facts.yaml) `NHL-10`, [6670](dct4/6670-rh67/facts.yaml) `RH-67` and 4 more |
| the ARM926 class (by the code) | `bb5` | ARM926, ARM926EJ-S |  | the cellular software sets up an MMU and uses the TCM region registers, nothing of ARM11's; ARM926 and ARM926EJ-S by the RAPGSM manuals — cp15::core_class_bb5; census:bb5 SoC | 114 | — | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2700 classic](bb5/2700-classic-rm561/facts.yaml) `RM-561`, [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578` and 110 more |
| the ARM11 class (by the code) | `bb5` | ARM1136, ARM1176 |  | the cellular software reads the ARM11 performance monitor and writes its remap registers; ARM1136 (RAPIDO) and ARM1176 (RAPUYAMA) by the documents — cp15::core_class_bb5; census:bb5 SoC | 78 | — | [5230](bb5/5230-rm588/facts.yaml) `RM-588`, [5250](bb5/5250-rm684/facts.yaml) `RM-684`, [5320 XpressMusic](bb5/5320-xpressmusic-rm409/facts.yaml) `RM-409`, [5320 XpressMusic](bb5/5320-xpressmusic-rm417/facts.yaml) `RM-417` and 74 more |
| a BB5 core class the code does not show | `bb5` |  |  | the E50's and E62's software shows no MMU set-up in the part the census probes | 3 | — | [E50](bb5/e50-rm170/facts.yaml) `RM-170`, [E50](bb5/e50-rm171/facts.yaml) `RM-171`, [E62](bb5/e62-rm88/facts.yaml) `RM-88` |

### DSPs and their arrangement

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| one Lead3 DSP, its program inside the MCU image | `dct4` |  |  | the UPP dies: one C55x-class DSP, one program a build, the MDI interface — the program is per build (578 distinct in 579 builds: the census's UPP builds with a DSP program, the second shelf's GSM and TDMA builds with them): a policy keyed on its CodeId is per build | 127 | — | [30](dct4/30-tme3/facts.yaml) `TME-3`, [31](dct4/31-tme4/facts.yaml) `TME-4`, [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1` and 123 more |
| a DSP head of count 0x00B7 (the CDMA builds) | `dct4` |  |  | the CDMA product types read in the clear carry a DSP program whose head has another count: another DSP software base | 9 | — | [1220](dct4/1220-nkc1/facts.yaml) `NKC-1`, [1260](dct4/1260-nkw1/facts.yaml) `NKW-1`, [2220](dct4/2220-rh40/facts.yaml) `RH-40`, [2220](dct4/2220-rh42/facts.yaml) `RH-42` and 5 more |
| a DSP head of count 0x006B (TDMA builds) | `dct4` |  |  | the 3520's, 3560's and 6560's builds carry a DSP program whose head has another count | 3 | — | [3520](dct4/3520-rh21/facts.yaml) `RH-21`, [3560](dct4/3560-rh14/facts.yaml) `RH-14`, [6560](dct4/6560-rh25/facts.yaml) `RH-25` |
| a DSP head of count 0x006C (TDMA builds) | `dct4` |  |  | the 6340's and 6360's builds carry a DSP program whose head has another count | 2 | — | [6340](dct4/6340-npm2nx/facts.yaml) `NPM-2NX`, [6360](dct4/6360-npw2nx/facts.yaml) `NPW-2NX` |
| the late Series 30 DSP head (count 0x00FF) | `dct4` |  |  | four late Series 30 product types carry a DSP head with three more halfwords before the count | 4 | — | [2300](dct4/2300-rm4/facts.yaml) `RM-4`, [2300](dct4/2300-rm5/facts.yaml) `RM-5`, [2600](dct4/2600-rh59/facts.yaml) `RH-59`, [2600b](dct4/2600b-rh60/facts.yaml) `RH-60` |
| two Lead3 DSPs (A-DSP and C-DSP), both programs inside the MCU image | `dct4` |  |  | TIKU: a cellular DSP and an application DSP, MADI task names beside MDI | 14 | — | [6170](dct4/6170-rm47/facts.yaml) `RM-47`, [6170](dct4/6170-rm85/facts.yaml) `RM-85`, [6170b](dct4/6170b-rm48/facts.yaml) `RM-48`, [6230](dct4/6230-rh12/facts.yaml) `RH-12` and 10 more |
| two DSP programs, both with the C-DSP head | `dct4` |  |  | five TIKU product types (the 6111, 7380, 8800 line, 6260... by their builds) carry two programs that both start the C-DSP way, and no block table | 5 | — | [6111](dct4/6111-rm82/facts.yaml) `RM-82`, [7380](dct4/7380-rm111/facts.yaml) `RM-111`, [8800](dct4/8800-rm13/facts.yaml) `RM-13`, [8800 Sirocco](dct4/8800-sirocco-rm165/facts.yaml) `RM-165` and 1 more |
| one Lead3 DSP, its program in the core's enciphered window | `dct4` |  |  | WD2: one program at the start of the window, the UPP head form; one program serves up to 17 builds | 14 | — | [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [3600](dct4/3600-nhm10/facts.yaml) `NHM-10`, [3650](dct4/3650-nhl8/facts.yaml) `NHL-8`, [6260](dct4/6260-rm25/facts.yaml) `RM-25` and 10 more |
| TMS320DA250 auxiliary DSP | `dct4` | TMS320DA250 |  | a second, separate DSP for music (the 3300, the N-Gage): its image ships in the package as a file of its own — nine distinct auxiliary DSP images of 1,506,378 bytes in the library (census:dct4 auxiliary DSP images) | 3 | c55x; its program in-package; at MADI, a UART from the MCU; its own NOR; needed for music and tones on the 3300 class | [3300](dct4/3300-nem1/facts.yaml) `NEM-1`, [3300b](dct4/3300b-nem2/facts.yaml) `NEM-2`, [N-Gage](dct4/n-gage-nem4/facts.yaml) `NEM-4` |
| the OMAP1510's DSP (APE) | `dct4` |  |  | the C55x DSP inside the application processor, linked to the cellular DSP by a PCM bus (XABUS) | 7 | — | [6620](dct4/6620-nhl12/facts.yaml) `NHL-12`, [7710](dct4/7710-rm12/facts.yaml) `RM-12`, [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4` and 3 more |
| the RAP's DSP, its program in a partition | `bb5` | DSP0, SOS\*DSP0, CDSP, Lead3 PH3, UMA 2.5 DSP megacell |  | one DSP on the RAP die: its program in the DSP0 partition (SOS\*DSP0 on the single-chip NAND phones), per build; 'Lead3 PH3' by the RAPGSM manuals, 'UMA 2.5 DSP megacell' by the RAPIDO's; MDI named by the software | 199 | — | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2700 classic](bb5/2700-classic-rm561/facts.yaml) `RM-561`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578`, [2730 classic](bb5/2730-classic-rm579/facts.yaml) `RM-579` and 195 more |
| the LDSP partition (RAPUYAMA) | `bb5` | LDSP |  | a second DSP-named partition on the RAPUYAMA phones (6.5 to 256 KiB, 5,632 bytes written in every core): what it holds is unknown | 22 | — | [5630 XpressMusic](bb5/5630-xpressmusic-rm431/facts.yaml) `RM-431`, [6260 slide](bb5/6260-slide-rm368/facts.yaml) `RM-368`, [6700 classic](bb5/6700-classic-rm470/facts.yaml) `RM-470`, [6700 slide](bb5/6700-slide-rm576/facts.yaml) `RM-576` and 18 more |
| HELEN3's C55x DSP (APE) | `bb5` | TMS320C55x |  | one TMS320C55x DSP subsystem in HELEN3, for audio and video on the application side, sharing a system DMA with the MPU | 24 | — | [6630](bb5/6630-rm1/facts.yaml) `RM-1`, [6680](bb5/6680-rm36/facts.yaml) `RM-36`, [6681](bb5/6681-rm57/facts.yaml) `RM-57`, [6682](bb5/6682-rm58/facts.yaml) `RM-58` and 20 more |
| the MAD's C54x DSP: mask ROM and an uploaded run | `dct3` | TI Lead DSP core, TMS320C542, API |  | a TI LEAD ('TMS320C542') DSP with its program in mask ROM (68 or 80 kW) and RAM (12 or 16 kW); the MCU image carries one run of C54x code it uploads through the API RAM (19,968 to 58,368 bytes) | 32 | c54x; its program on-chip; at the MAD's MCU-DSP mailbox: a shared memory window, through which the MCU also uploads one run of code; needed for everything the DSP does: the radio's and the audio's signal processing | [2100](dct3/2100-nam2/facts.yaml) `NAM-2`, [3210](dct3/3210-nse8/facts.yaml) `NSE-8`, [3310](dct3/3310-nhm5/facts.yaml) `NHM-5`, [3330](dct3/3330-nhm6/facts.yaml) `NHM-6` and 28 more |

### Links between processors

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| the BB5 CMT to APE link (eight wires) | `bb5` | MESSI_CMT, SSI1, CMT-APE (SSI) interface |  | the link between a RAP modem and its application processor: eight wires, flag, ready, data and wake each way (the RAP's GENIO16-23, bus MESSI_CMT, to the application processor's caflag ... acwake pins or its SSI1 block), beside PURX, SysClk 19.2 MHz on request and the sleep lines; one design from the 6630 to the N96; the protocol is named nowhere | 25 | — | [6630](bb5/6630-rm1/facts.yaml) `RM-1`, [6680](bb5/6680-rm36/facts.yaml) `RM-36`, [6681](bb5/6681-rm57/facts.yaml) `RM-57`, [E70](bb5/e70-rm10/facts.yaml) `RM-10` and 21 more |
| XBUS and XABUS (UPP to OMAP1510) | `dct4` | XBUS, XABUS |  | the links between the cellular node and the OMAP1510 of the two-node DCT-4 phones: XBUS for messages, XABUS for audio | 7 | — | [6620](dct4/6620-nhl12/facts.yaml) `NHL-12`, [7710](dct4/7710-rm12/facts.yaml) `RM-12`, [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4` and 3 more |
| MADI to the auxiliary music DSP | `dct4` | MADI |  | the MCU's link to the DA250 audio processor of the 3300, 3300b and N-Gage | 3 | — | [3300](dct4/3300-nem1/facts.yaml) `NEM-1`, [3300b](dct4/3300b-nem2/facts.yaml) `NEM-2`, [N-Gage](dct4/n-gage-nem4/facts.yaml) `NEM-4` |
| FBUS or a UART to a second processor (DCT-3) | `dct3` | FBUS, MBUS |  | the phone engine's serial link to a second processor: the 9110's PDA side (a UART as FBUS, MBUS, a power-on line and status lines), the 5510's UI microcontroller (FBUS) | 2 | — | [5510](dct3/5510-npm5/facts.yaml) `NPM-5`, [9110](dct3/9110-rae2/facts.yaml) `RAE-2` |

### Hardware block address tables

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| the UPP block table, 24 rows | `dct4` |  |  | the linker's hardware rows of the 6220, 6820, 3200, 3220, 6020, 7260 and the Communicators' CMT images | 25 | — | [2650](dct4/2650-rh53/facts.yaml) `RH-53`, [3200](dct4/3200-rh30/facts.yaml) `RH-30`, [3200](dct4/3200-rh31/facts.yaml) `RH-31`, [3220](dct4/3220-rh37/facts.yaml) `RH-37` and 21 more |
| the UPP block table, 25 rows | `dct4` |  |  | the same rows and one more (0x05000FE0): the 6610i, the 7210 line, the 3100, the 3300, the Series 30 phones | 51 | — | [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1100](dct4/1100-rh36/facts.yaml) `RH-36`, [1100](dct4/1100-rh38/facts.yaml) `RH-38`, [1101](dct4/1101-rh75/facts.yaml) `RH-75` and 47 more |
| a TIKU block table, 52 rows | `dct4` |  |  | the 6230 from 05.24 on, the 6230i, the 7280 | 6 | — | [6230](dct4/6230-rh12/facts.yaml) `RH-12`, [6230b](dct4/6230b-rh28/facts.yaml) `RH-28`, [6230i](dct4/6230i-rm72/facts.yaml) `RM-72`, [6230i](dct4/6230i-rm73/facts.yaml) `RM-73` and 2 more |
| a TIKU block table, 57 rows | `dct4` |  |  | the 6230 up to 04.44, the 6170, the 7270 | 7 | — | [6170](dct4/6170-rm47/facts.yaml) `RM-47`, [6170](dct4/6170-rm85/facts.yaml) `RM-85`, [6170b](dct4/6170b-rm48/facts.yaml) `RM-48`, [6230](dct4/6230-rh12/facts.yaml) `RH-12` and 3 more |
| a TIKU block table, 48 rows | `dct4` |  |  | the three WCDMA product types | 3 | — | [6650](dct4/6650-nhm1/facts.yaml) `NHM-1`, [6651](dct4/6651-nmm1/facts.yaml) `NMM-1`, [7600](dct4/7600-nmm3/facts.yaml) `NMM-3` |
| a TIKU block table, 54 rows | `dct4` |  |  | one 6650 build | 1 | — | [6650](dct4/6650-nhm1/facts.yaml) `NHM-1` |

### PMICs

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| UEMK_EDGE | `dct4` |  | 4370959 | the UEM for EDGE boards: 32 CBUS registers, seven power modes | 13 | — | [3100b](dct4/3100b-rh50/facts.yaml) `RH-50`, [3108](dct4/3108-rh6/facts.yaml) `RH-6`, [3200](dct4/3200-rh30/facts.yaml) `RH-30`, [3200](dct4/3200-rh31/facts.yaml) `RH-31` and 9 more |
| UEMK | `dct4` |  | 4370825, 4376001 | the UEM of the UPP8M phones (4.4, "W-DOG ENA") | 62 | — | [30](dct4/30-tme3/facts.yaml) `TME-3`, [32](dct4/32-dtx3/facts.yaml) `DTX-3`, [616](dct4/616-rv1/facts.yaml) `RV-1`, [1100](dct4/1100-rh18/facts.yaml) `RH-18` and 58 more |
| UEM (v4.x, v6.0) | `dct4` |  | 4370805, 4370841 | the first UEM: the 8310 line, the CDMA and TDMA phones — seven power modes like UEMK [C]; whether its register map differs is not established [U] | 28 | — | [32](dct4/32-dtx3/facts.yaml) `DTX-3`, [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1`, [2220](dct4/2220-rh40/facts.yaml) `RH-40` and 24 more |
| UEMC | `dct4` |  | 4376401 | a UEM variant (4.4, lead-free, VCORE 1.5 V) | 13 | — | [2115i](dct4/2115i-rh66/facts.yaml) `RH-66`, [2118](dct4/2118-rh77/facts.yaml) `RH-77`, [2125](dct4/2125-rh71/facts.yaml) `RH-71`, [2255](dct4/2255-rm97/facts.yaml) `RM-97` and 9 more |
| UEMCR | `dct4` |  |  | a UEM variant read on one product type | 1 | — | [2366i](dct4/2366i-rm155/facts.yaml) `RM-155` |
| UEMCLite (LITTI, Liteplus) | `dct4` | UEMCLITE V2.2, UEMCLITE_V3.0_WD_ENA, LITTI V2.3E, Liteplus v2.2 | 4376521, 4376573 | the reduced UEM of the low-end phones: five power modes, no backup-battery input — one item and one module for the three names the documents print on these product types -- UEMCLite, LITTI and Liteplus -- until their register maps are read: prior work's corrections hold Liteplus V2.2 (TFBGA148) a part distinct from the UEMCLite (TFBGA120) and name LITTI the UPPCosto's mixed-signal ASIC (the catalog's corrections) [U: whether the three differ to the software] | 54 | — | [1110](dct4/1110-rh69/facts.yaml) `RH-69`, [1110](dct4/1110-rh70/facts.yaml) `RH-70`, [1112](dct4/1112-rh92/facts.yaml) `RH-92`, [1112](dct4/1112-rh93/facts.yaml) `RH-93` and 50 more |
| UEMEK | `dct4` | UEMEK V2.0, UEMEK2v0 | 4376371, 4371701 | a 244-ball UEM with an integrated hands-free amplifier and a CBUS map of its own | 42 | — | [2865](dct4/2865-rm193/facts.yaml) `RM-193`, [3152](dct4/3152-rm61/facts.yaml) `RM-61`, [3155](dct4/3155-rm41/facts.yaml) `RM-41`, [3220](dct4/3220-rh37/facts.yaml) `RH-37` and 38 more |
| UEME | `dct4` |  |  | the 6230's UEM: version 2.0, TFBGA244, marked 4370945 (the 6230's silicon.pmic); two CBUS register banks | 7 | — | [616](dct4/616-rv1/facts.yaml) `RV-1`, [6230](dct4/6230-rh12/facts.yaml) `RH-12`, [6230b](dct4/6230b-rh28/facts.yaml) `RH-28`, [6260](dct4/6260-rm25/facts.yaml) `RM-25` and 3 more |
| AEM | `dct4` |  |  | the energy-management ASIC read on two product types | 2 | — | [6650](dct4/6650-nhm1/facts.yaml) `NHM-1`, [7650](dct4/7650-nhl2na/facts.yaml) `NHL-2NA` |
| Retu | `bb5` | RETU 3.02, EM ASIC | 4396177 | the first BB5 energy-management ASIC: start-up and reset, the RTC, the SIM interface, the audio codec and amplifiers, the A/D converter, regulators, vibra; on CBUS | 50 | — | [3109 classic](bb5/3109-classic-rm274/facts.yaml) `RM-274`, [3110 classic](bb5/3110-classic-rm237/facts.yaml) `RM-237`, [3250](bb5/3250-rm38/facts.yaml) `RM-38`, [3500 classic](bb5/3500-classic-rm272/facts.yaml) `RM-272` and 46 more |
| Tahvo | `bb5` | TAHVO V4.1, TAHVO V5.2 |  | Retu's companion: charging, the USB/FBUS transceiver, the accessory supply, LED and vibra drivers; on CBUS | 50 | — | [3109 classic](bb5/3109-classic-rm274/facts.yaml) `RM-274`, [3110 classic](bb5/3110-classic-rm237/facts.yaml) `RM-237`, [3250](bb5/3250-rm38/facts.yaml) `RM-38`, [3500 classic](bb5/3500-classic-rm272/facts.yaml) `RM-272` and 46 more |
| VILMA / AVILMA / AVILMAS | `bb5` | VILMA 1.04C, AVILMA 1.05C, AVILMAS 1.06D |  | the second BB5 energy-management ASIC (AVILMA: VILMA with an EMC part stacked on it; AVILMAS on late boards): Retu's role beside BETTY — the lineage [D]: the S60 cores of the VILMA and BETTY phones name the drivers hw_retu.c and hw_tahvo.c (census:bb5 SoC [C:fw]: 446 cores), and a public driver reads VILMA through Retu's register file, told apart by one bit of the revision register [W] (https://raw.githubusercontent.com/torvalds/linux/master/drivers/mfd/retu-mfd.c, read 2026-10-09); AVILMA and AVILMAS are its later chips | 109 | — | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2700 classic](bb5/2700-classic-rm561/facts.yaml) `RM-561`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578`, [2730 classic](bb5/2730-classic-rm579/facts.yaml) `RM-579` and 105 more |
| BETTY | `bb5` | BETTY V2.1, BETTY V2.2 |  | VILMA's companion: Tahvo's role (charging, the USB/FBUS transceiver, supplies); its core supply off on the RAPIDO engines — the lineage [D]: the S60 cores of the VILMA and BETTY phones name the drivers hw_retu.c and hw_tahvo.c (census:bb5 SoC [C:fw]: 446 cores), and a public driver reads BETTY through Tahvo's register file, told apart by one bit of the revision register [W] (https://raw.githubusercontent.com/torvalds/linux/master/drivers/mfd/retu-mfd.c, read 2026-10-09) | 107 | — | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2700 classic](bb5/2700-classic-rm561/facts.yaml) `RM-561`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578`, [2730 classic](bb5/2730-classic-rm579/facts.yaml) `RM-579` and 103 more |
| Gazoo | `bb5` | GAZOO, Gazoo v3.4, Gazoo V3.5 |  | one energy-management ASIC in place of two (the RAPUYAMA and RAPS2 phones; an SD level shifter inside) — a lineage of its own [D]: the RAPUYAMA S60 cores name one driver, hw_gazoo.c (census:bb5 SoC [C:fw]: 18 product types); its register map is not read [U] | 29 | — | [3710 fold](bb5/3710-fold-rm509/facts.yaml) `RM-509`, [3710 fold](bb5/3710-fold-rm510/facts.yaml) `RM-510`, [5330 XpressMusic](bb5/5330-xpressmusic-rm615/facts.yaml) `RM-615`, [5630 XpressMusic](bb5/5630-xpressmusic-rm431/facts.yaml) `RM-431` and 25 more |
| Pearl | `bb5` | PEARL v2.2E, Pearl v4.0E, PEARL_J |  | Gazoo's alternative on the same position (Pearl v2.2E, v4.0E, PEARL_J) — the lineage [D]: the boards that carry Pearl alone name the driver hw_gazoo.c and spell GAZOO, never Pearl (census:bb5 SoC [C:fw]; their silicon.companions cells); Gazoo's alternative on one position | 24 | — | [3710 fold](bb5/3710-fold-rm509/facts.yaml) `RM-509`, [3710 fold](bb5/3710-fold-rm510/facts.yaml) `RM-510`, [6260 slide](bb5/6260-slide-rm368/facts.yaml) `RM-368`, [6710 Navigator](bb5/6710-navigator-rm491/facts.yaml) `RM-491` and 20 more |
| Menelaus | `bb5` | Menelaus1 V2.1, Menelaus1 V2.2, TWL92230 |  | the OMAP2420's power IC on its own I2C, which also carries the card or eMMC transceiver | 11 | — | [E90](bb5/e90-ra6/facts.yaml) `RA-6`, [N82](bb5/n82-rm313/facts.yaml) `RM-313`, [N93](bb5/n93-rm55/facts.yaml) `RM-55`, [N93](bb5/n93-rm153/facts.yaml) `RM-153` and 7 more |
| Touareg | `bb5` | Touareg1bis STW4811, STW4811 |  | the Nomadik's power IC (N96) | 2 | — | [N96](bb5/n96-rm247/facts.yaml) `RM-247`, [N96](bb5/n96-rm472/facts.yaml) `RM-472` |
| Loviisa (Broadcom BCM59036) | `bb5` | BCM59036, BCM 59036 |  | the power-management unit of the Juno single-chip phones: N2201 'Loviisa', a Broadcom BCM59036, by the documents — the juno family's power-management unit | 5 | — | [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586`, [7020](bb5/7020-rm497/facts.yaml) `RM-497`, [C3-00](bb5/c3-00-rm614/facts.yaml) `RM-614`, [X2-00](bb5/x2-00-rm618/facts.yaml) `RM-618` and 1 more |
| CCONT | `dct3` | CCONT 2F, 2H, 2I, 2M, Ccont2i, ccont 2m | 4370467, 4370719 | the DCT-3 power ASIC: regulators, the SIM interface, the RTC, the watchdog, the A/D converter; on the MAD's serial bus beside the display | 38 | — | [2100](dct3/2100-nam2/facts.yaml) `NAM-2`, [3210](dct3/3210-nse8/facts.yaml) `NSE-8`, [3310](dct3/3310-nhm5/facts.yaml) `NHM-5`, [3330](dct3/3330-nhm6/facts.yaml) `NHM-6` and 34 more |

### Gauges and supplies

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| ZOCUS current sensor (LM3819, LM3820) | `dct4` | LM3819, LM3820, driver zocus | 4341535, 4341705 | a battery-current gauge on CBUS | 38 | — | [3152](dct4/3152-rm61/facts.yaml) `RM-61`, [3155](dct4/3155-rm41/facts.yaml) `RM-41`, [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [3600](dct4/3600-nhm10/facts.yaml) `NHM-10` and 34 more |
| core DC/DC converters and regulators | `dct4` | LM2708H, LM3661, NCP1500, LP3985, LP3928, LP3999, LP2985 |  | discrete supplies beside the PMIC (core voltage, camera and card rails) | 60 | — | [2112](dct4/2112-rh57/facts.yaml) `RH-57`, [2118](dct4/2118-rh77/facts.yaml) `RH-77`, [2125](dct4/2125-rh71/facts.yaml) `RH-71`, [2366i](dct4/2366i-rm155/facts.yaml) `RM-155` and 56 more |

### RF ICs

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| HELGO73A | `dct4` |  | 4370949 | a GSM RF IC on the RF serial bus (TFBGA108) | 17 | — | [3200](dct4/3200-rh30/facts.yaml) `RH-30`, [3200](dct4/3200-rh31/facts.yaml) `RH-31`, [3300](dct4/3300-nem1/facts.yaml) `NEM-1`, [3300b](dct4/3300b-nem2/facts.yaml) `NEM-2` and 13 more |
| HLGA618A (Helga) | `dct4` |  | 4370895 | a GSM RF IC on the RF serial bus (TFBGA108) | 7 | — | [5100](dct4/5100-npm6/facts.yaml) `NPM-6`, [5100](dct4/5100-npm6x/facts.yaml) `NPM-6X`, [6610](dct4/6610-nhl4u/facts.yaml) `NHL-4U`, [6610i](dct4/6610i-rm37/facts.yaml) `RM-37` and 3 more |
| HELGO85 / HELGO86 (EDGE) | `dct4` | HELGO85G, HELGO86G | 4371005 | the GSM and EDGE RF IC of the later phones (TFBGA88) | 33 | — | [3220](dct4/3220-rh37/facts.yaml) `RH-37`, [3220b](dct4/3220b-rh49/facts.yaml) `RH-49`, [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [5140](dct4/5140-npl4/facts.yaml) `NPL-4` and 29 more |
| a Helgo the documents do not version | `dct4` |  |  | the RF IC of two TIKU product types, printed "Helgo" without its number | 2 | — | [6230i](dct4/6230i-rm72/facts.yaml) `RM-72`, [7280](dct4/7280-rm14/facts.yaml) `RM-14` |
| HONI56F (Honi) | `dct4` |  |  | an EDGE-capable RF IC (LFBGA88): the 6810 and the 9300 line | 4 | — | [6810](dct4/6810-rm2/facts.yaml) `RM-2`, [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4`, [9300i](dct4/9300i-ra8/facts.yaml) `RA-8` |
| HAGAR 5 | `dct3` `dct4` | HAGAR 3, HAGAR 4 | 4370781, 4370667, 4370731 | the RF IC of the first UPP8M phones and, as HAGAR 3, 4 and 5, of DCT-3's MAD2WD1 phones (LFBGA80) | 28 | — | [30](dct4/30-tme3/facts.yaml) `TME-3`, [32](dct4/32-dtx3/facts.yaml) `DTX-3`, [2100](dct3/2100-nam2/facts.yaml) `NAM-2`, [3310](dct3/3310-nhm5/facts.yaml) `NHM-5` and 24 more |
| Mjoelner (PMB3346, PMB3347) | `dct4` | PMB3346, PMB3347 | 4370867, 4380013, 4380015, 4380061 | a GSM RF IC (LFBGA80): the Series 30 line, the 6600, the N-Gage | 28 | — | [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1`, [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1100](dct4/1100-rh36/facts.yaml) `RH-36` and 24 more |
| Hugin+ (PMB3258) | `dct4` | PMB3258 V1.1 | 4380103 | the GSM RF IC of the late low-end phones (VQFN48) | 44 | — | [1110](dct4/1110-rh69/facts.yaml) `RH-69`, [1110](dct4/1110-rh70/facts.yaml) `RH-70`, [1112](dct4/1112-rh92/facts.yaml) `RH-92`, [1112](dct4/1112-rh93/facts.yaml) `RH-93` and 40 more |
| UPPCosto's own radio (DRP2) | `dct4` |  |  | the radio inside the UPPCosto die; a front-end module outside | 8 | — | [1112](dct4/1112-rh94/facts.yaml) `RH-94`, [1112](dct4/1112-rh95/facts.yaml) `RH-95`, [1200](dct4/1200-rh99/facts.yaml) `RH-99`, [1200b](dct4/1200b-rh100/facts.yaml) `RH-100` and 4 more |
| the WCDMA RF set (TEX, REX, HEX) | `dct4` |  |  | the WCDMA transmitter and receiver ICs of the 6650, 6651 and 7600 | 2 | — | [6650](dct4/6650-nhm1/facts.yaml) `NHM-1`, [7600](dct4/7600-nmm3/facts.yaml) `NMM-3` |
| the CDMA RF sets | `dct4` | Jedi CX74050, Yoda Dig-V1, Alfred, BatmanD, RobinD, Jupiter D4 PMB3365G, Batman STB7102, Hornet RF2357, Tomcat RF2356 |  | the RF ICs of the CDMA phones: Jedi, Yoda and Alfred; BatmanD and RobinD; Jupiter and Batman | 31 | — | [2112](dct4/2112-rh57/facts.yaml) `RH-57`, [2115i](dct4/2115i-rh66/facts.yaml) `RH-66`, [2118](dct4/2118-rh77/facts.yaml) `RH-77`, [2125](dct4/2125-rh71/facts.yaml) `RH-71` and 27 more |
| the TDMA RF sets | `dct4` | Safari_T2 A807HEGT, OM5968, Taco V3 TZC8CRTT | 4370777, 4370915 | the RF ICs of the TDMA phones: Safari_T2 with the OM5968 up-converter; Taco V3 | 14 | — | [1220](dct4/1220-nkc1/facts.yaml) `NKC-1`, [2220](dct4/2220-rh40/facts.yaml) `RH-40`, [2220](dct4/2220-rh42/facts.yaml) `RH-42`, [2260](dct4/2260-rh39/facts.yaml) `RH-39` and 10 more |
| Hinku and Vinku | `bb5` | HINKU310A, VINKU314A, VINKU415A | 4380039, 4380041, 4380093 | the receive and transmit ASICs of the first WCDMA BB5 phones (the 6630 line, N70, N71, N90, N91) | 14 | — | [6630](bb5/6630-rm1/facts.yaml) `RM-1`, [6680](bb5/6680-rm36/facts.yaml) `RM-36`, [6681](bb5/6681-rm57/facts.yaml) `RM-57`, [6682](bb5/6682-rm58/facts.yaml) `RM-58` and 10 more |
| Ahne (AHNE301A / 400A / 401A) | `bb5` | AHNE301A, AHNE400A, AHNE401A |  | the RF ASIC of the RAPGSM and RAP3G one-node phones | 32 | — | [3109 classic](bb5/3109-classic-rm274/facts.yaml) `RM-274`, [3110 classic](bb5/3110-classic-rm237/facts.yaml) `RM-237`, [3250](bb5/3250-rm38/facts.yaml) `RM-38`, [3500 classic](bb5/3500-classic-rm272/facts.yaml) `RM-272` and 28 more |
| Ahneus (AHNEUS203A / 204A) | `bb5` | AHNEUS203A, AHNEUS204A |  | the RF ASIC of most RAP3GS, RAPS and RAPIDO phones | 65 | — | [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578`, [2730 classic](bb5/2730-classic-rm579/facts.yaml) `RM-579`, [3120 classic](bb5/3120-classic-rm364/facts.yaml) `RM-364`, [3120 classic](bb5/3120-classic-rm365/facts.yaml) `RM-365` and 61 more |
| PIHI RF module | `bb5` | PIHI2.22, PIHI_N2.0, PIHI_2.11 |  | the RF module of the N73, N80, N92, N93 and the RAP3G Series 40 phones (PIHI 2.11, 2.22, N2.0) | 13 | — | [6151](bb5/6151-rm200/facts.yaml) `RM-200`, [6233](bb5/6233-rm145/facts.yaml) `RM-145`, [6234](bb5/6234-rm123/facts.yaml) `RM-123`, [6280](bb5/6280-rm78/facts.yaml) `RM-78` and 9 more |
| Vapaus | `bb5` |  |  | the RF ASIC of the N85, N86 and the RAPUYAMA S60 phones | 39 | — | [3710 fold](bb5/3710-fold-rm509/facts.yaml) `RM-509`, [3710 fold](bb5/3710-fold-rm510/facts.yaml) `RM-510`, [5330 XpressMusic](bb5/5330-xpressmusic-rm615/facts.yaml) `RM-615`, [5630 XpressMusic](bb5/5630-xpressmusic-rm431/facts.yaml) `RM-431` and 35 more |
| HuginPM (PMB3280) | `bb5` | PMB3280, HuginPM |  | the RF IC of the 6303 classic and later RAPS phones | 5 | — | [3720 classic](bb5/3720-classic-rm518/facts.yaml) `RM-518`, [6303 classic](bb5/6303-classic-rm443/facts.yaml) `RM-443`, [6303i classic](bb5/6303i-classic-rm638/facts.yaml) `RM-638`, [7510 Supernova](bb5/7510-supernova-rm398/facts.yaml) `RM-398` and 1 more |
| RF9006 / RF9009 | `bb5` | RF9006, RF9009 |  | a third RF IC on some RAPS and RAP3GS Series 40 boards | 8 | — | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2700 classic](bb5/2700-classic-rm561/facts.yaml) `RM-561`, [3600 slide](bb5/3600-slide-rm352/facts.yaml) `RM-352`, [5310 XpressMusic](bb5/5310-xpressmusic-rm303/facts.yaml) `RM-303` and 4 more |
| the Linko RF set | `bb5` | Linko |  | the RF set of the C3-01 and X3-02 and the Symbian^3 phones (Alli, Aura, Ukko, QuBBE) | 8 | — | [C3-01](bb5/c3-01-rm640/facts.yaml) `RM-640`, [C6-01](bb5/c6-01-rm718/facts.yaml) `RM-718`, [C7-00](bb5/c7-00-rm675/facts.yaml) `RM-675`, [E6-00](bb5/e6-00-rm609/facts.yaml) `RM-609` and 4 more |
| CRFU and SUMMA / PLUSSA | `dct3` | CRFU1a, CRFU2a, CRFU3, SUMMA v2, PLUSSA |  | the RF front end and PLL ASICs of the MAD2 and MAD2PR1 phones | 15 | — | [3210](dct3/3210-nse8/facts.yaml) `NSE-8`, [5110](dct3/5110-nse1/facts.yaml) `NSE-1`, [5110i](dct3/5110i-nse2/facts.yaml) `NSE-2`, [5130](dct3/5130-nsk1/facts.yaml) `NSK-1` and 11 more |

### Power amplifiers and front ends

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| power amplifiers and front-end modules | `dct4` `bb5` | RF9250, RF3282, RF3283, RF9203, RF9219, RF3132, PF09003BN, PF08125B, PF09015B, PF88112BS, CX77145, BGY504 |  | power amplifiers, antenna switches and front-end modules: analogue — the firmware sees them through the PMIC ADC (PA temperature) and the DSP ramp only | 332 | — | [30](dct4/30-tme3/facts.yaml) `TME-3`, [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1`, [1100](dct4/1100-rh18/facts.yaml) `RH-18` and 328 more |

### Flash, RAM and combo packages

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| 16 Mbit NOR | `dct3` `dct4` |  |  | a 16 Mbit NOR flash die | 31 | — | [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1100](dct4/1100-rh36/facts.yaml) `RH-36`, [1100](dct4/1100-rh38/facts.yaml) `RH-38`, [1220](dct4/1220-nkc1/facts.yaml) `NKC-1` and 27 more |
| 32 Mbit NOR | `dct3` `dct4` |  |  | a 32 Mbit NOR flash die | 36 | — | [30](dct4/30-tme3/facts.yaml) `TME-3`, [31](dct4/31-tme4/facts.yaml) `TME-4`, [32](dct4/32-dtx3/facts.yaml) `DTX-3`, [1110](dct4/1110-rh69/facts.yaml) `RH-69` and 32 more |
| 64 Mbit NOR | `dct4` |  |  | a 64 Mbit NOR flash die | 43 | — | [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1`, [810](dct4/810-tfe4r/facts.yaml) `TFE-4R`, [2112](dct4/2112-rh57/facts.yaml) `RH-57` and 39 more |
| 128 Mbit NOR | `dct4` |  |  | a 128 Mbit NOR flash die | 35 | — | [2680 slide](dct4/2680-slide-rm392/facts.yaml) `RM-392`, [2680 slide](dct4/2680-slide-rm393/facts.yaml) `RM-393`, [2680 slide](dct4/2680-slide-rm500/facts.yaml) `RM-500`, [3230](dct4/3230-rm51/facts.yaml) `RM-51` and 31 more |
| 256 Mbit NOR | `dct4` |  |  | a 256 Mbit NOR flash die or pair | 6 | — | [2330 classic](dct4/2330-classic-rm512/facts.yaml) `RM-512`, [2330 classic](dct4/2330-classic-rm513/facts.yaml) `RM-513`, [2865](dct4/2865-rm193/facts.yaml) `RM-193`, [3152](dct4/3152-rm61/facts.yaml) `RM-61` and 2 more |
| 64 Mbit NOR + 4 Mbit SRAM combo | `dct4` |  |  | a combo package | 11 | — | [3100](dct4/3100-rh19/facts.yaml) `RH-19`, [3100b](dct4/3100b-rh50/facts.yaml) `RH-50`, [3108](dct4/3108-rh6/facts.yaml) `RH-6`, [3200](dct4/3200-rh30/facts.yaml) `RH-30` and 7 more |
| 64 Mbit NOR + 16 Mbit UtRAM combo | `dct4` |  |  | a combo package | 2 | — | [2125](dct4/2125-rh71/facts.yaml) `RH-71`, [2650](dct4/2650-rh53/facts.yaml) `RH-53` |
| 64 Mbit NOR + 16 Mbit PSRAM combo | `dct4` |  |  | a combo package | 2 | — | [6015](dct4/6015-rh55/facts.yaml) `RH-55`, [6030b](dct4/6030b-rm225/facts.yaml) `RM-225` |
| 128 Mbit NOR + 8 Mbit SRAM combo | `dct4` |  | 4341445, 4341501 | a combo package (the 6220's and the 6610i's) | 11 | — | [3105](dct4/3105-rh48/facts.yaml) `RH-48`, [3300b](dct4/3300b-nem2/facts.yaml) `NEM-2`, [6108](dct4/6108-rh4/facts.yaml) `RH-4`, [6220](dct4/6220-rh20/facts.yaml) `RH-20` and 7 more |
| 128 Mbit NOR + 16 Mbit UtRAM combo | `dct4` |  | 4347029, 4347043 | a combo package (the 6220's from hardware id 0913; the later alternative on the 7250 and the 7250i, by bulletin; the 3220's under its own code) | 15 | — | [3125](dct4/3125-rh61/facts.yaml) `RH-61`, [3205](dct4/3205-rm11/facts.yaml) `RM-11`, [3220](dct4/3220-rh37/facts.yaml) `RH-37`, [3220b](dct4/3220b-rh49/facts.yaml) `RH-49` and 11 more |
| 128 Mbit NOR + 16 Mbit PSRAM combo | `dct4` |  |  | a combo package | 17 | — | [1600b](dct4/1600b-rh65/facts.yaml) `RH-65`, [2366i](dct4/2366i-rm155/facts.yaml) `RM-155`, [2610](dct4/2610-rh86/facts.yaml) `RH-86`, [2610](dct4/2610-rh87/facts.yaml) `RH-87` and 13 more |
| 256 Mbit NOR + 32 Mbit PSRAM combo | `dct4` |  |  | a combo package | 23 | — | [1680 classic](dct4/1680-classic-rm394/facts.yaml) `RM-394`, [1680 classic](dct4/1680-classic-rm395/facts.yaml) `RM-395`, [1680 classic](dct4/1680-classic-rm490/facts.yaml) `RM-490`, [1681 classic](dct4/1681-classic-rh118/facts.yaml) `RH-118` and 19 more |
| SDRAM | `dct4` `bb5` | K4M28163PF, K4M51163PE, MT48H4M16LF, K4S64163 |  | external synchronous DRAM (TIKU, WD2 and the OMAP side on DCT-4; the application engine and the first RAP engines on BB5): 8 or 16 MiB by the DCT-4 images | 81 | — | [2865](dct4/2865-rm193/facts.yaml) `RM-193`, [3152](dct4/3152-rm61/facts.yaml) `RM-61`, [3155](dct4/3155-rm41/facts.yaml) `RM-41`, [3230](dct4/3230-rm51/facts.yaml) `RM-51` and 77 more |
| NAND flash | `dct4` `bb5` | TH58MBG04G1XG, KAK13N006C |  | NAND flash beside the NOR: the user drive of the TIKU phones and the later Series 40 phones; on BB5 the application engine's boot and file store beside the cellular engine's NOR | 71 | — | [6111](dct4/6111-rm82/facts.yaml) `RM-82`, [6170](dct4/6170-rm47/facts.yaml) `RM-47`, [6170b](dct4/6170b-rm48/facts.yaml) `RM-48`, [6230](dct4/6230-rh12/facts.yaml) `RH-12` and 67 more |
| DiskOnChip (MDOC) | `dct4` |  |  | the application side's mass memory on the OMAP phones | 6 | — | [7710](dct4/7710-rm12/facts.yaml) `RM-12`, [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4`, [9300i](dct4/9300i-ra8/facts.yaml) `RA-8` and 2 more |
| burst NOR on the cellular engine | `bb5` |  |  | a burst-mode NOR with a multiplexed address/data bus (64 to 512 Mbit), alone or in a combo with the DDR: the NOR model with a die row each | 121 | — | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2700 classic](bb5/2700-classic-rm561/facts.yaml) `RM-561`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578`, [2730 classic](bb5/2730-classic-rm579/facts.yaml) `RM-579` and 117 more |
| DDR SDRAM | `bb5` | DDR, DDR DRAM |  | mobile DDR SDRAM, in a combo or package-on-package with the flash, or stacked on the die | 179 | — | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578`, [3109 classic](bb5/3109-classic-rm274/facts.yaml) `RM-274` and 175 more |
| MuxOneNAND ('M3') | `bb5` | M3, MuxedOneNAND, MuxOneNAND, OneNAND |  | a OneNAND-class flash on a multiplexed bus, the boot medium of the one-node NAND phones and the OMAP2420's PoP flash | 99 | — | [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586`, [3710 fold](bb5/3710-fold-rm509/facts.yaml) `RM-509`, [3710 fold](bb5/3710-fold-rm510/facts.yaml) `RM-510`, [5230](bb5/5230-rm588/facts.yaml) `RM-588` and 95 more |
| eMMC | `bb5` | moviNAND, HS-MMC, iNAND |  | an embedded MultiMediaCard (moviNAND, HS-MMC) as mass memory, on the engine's or the application processor's MMC host | 17 | — | [6500 classic](bb5/6500-classic-rm265/facts.yaml) `RM-265`, [7900 Prism](bb5/7900-prism-rm264/facts.yaml) `RM-264`, [8800 Arte](bb5/8800-arte-rm233/facts.yaml) `RM-233`, [C7-00](bb5/c7-00-rm675/facts.yaml) `RM-675` and 13 more |
| the N91's hard disk | `bb5` |  |  | a 4 or 8 GB hard disk on the application processor's MMC/SDIO port behind a level shifter: an MMC-interface device, guarded by an accelerometer | 2 | — | [N91](bb5/n91-rm43/facts.yaml) `RM-43`, [N91](bb5/n91-rm158/facts.yaml) `RM-158` |
| a serial EEPROM | `dct3` | 24Cxx (the record) |  | a separate serial EEPROM (16 to 512 kbit) on general-purpose MAD pins, where the flash does not stand in for one | 22 | — | [3210](dct3/3210-nse8/facts.yaml) `NSE-8`, [5110](dct3/5110-nse1/facts.yaml) `NSE-1`, [5110i](dct3/5110i-nse2/facts.yaml) `NSE-2`, [5120](dct3/5120-nsc1/facts.yaml) `NSC-1` and 18 more |
| 8 Mbit NOR | `dct3` |  |  | an 8 Mbit NOR | 12 | — | [5110](dct3/5110-nse1/facts.yaml) `NSE-1`, [5110i](dct3/5110i-nse2/facts.yaml) `NSE-2`, [5120](dct3/5120-nsc1/facts.yaml) `NSC-1`, [5130](dct3/5130-nsk1/facts.yaml) `NSK-1` and 8 more |
| SRAM | `dct3` `dct4` |  |  | an external SRAM (512 kbit to 4 Mbit) | 39 | — | [2100](dct3/2100-nam2/facts.yaml) `NAM-2`, [3210](dct3/3210-nse8/facts.yaml) `NSE-8`, [3310](dct3/3310-nhm5/facts.yaml) `NHM-5`, [3330](dct3/3330-nhm6/facts.yaml) `NHM-6` and 35 more |

### Memory cards

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| MMC / RS-MMC card | `dct4` `bb5` | driver mmc, mmc.pdd, medmmc.pdd |  | a memory-card slot on the SoC's card interface, through a level shifter | 40 | — | [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [3300](dct4/3300-nem1/facts.yaml) `NEM-1`, [3300b](dct4/3300b-nem2/facts.yaml) `NEM-2`, [3600](dct4/3600-nhm10/facts.yaml) `NHM-10` and 36 more |
| miniSD / microSD card | `dct4` `bb5` |  |  | an SD-family card slot | 170 | — | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2700 classic](bb5/2700-classic-rm561/facts.yaml) `RM-561`, [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578` and 166 more |
| R-UIM | `dct4` |  |  | the CDMA identity module | 6 | — | [2125](dct4/2125-rh71/facts.yaml) `RH-71`, [2270](dct4/2270-rh3p/facts.yaml) `RH-3P`, [2280](dct4/2280-rh17/facts.yaml) `RH-17`, [2355](dct4/2355-rm121/facts.yaml) `RM-121` and 2 more |

### Displays

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| monochrome 84 x 48 | `dct3` `dct4` |  |  | the main display, by its raster | 43 | — | [1220](dct4/1220-nkc1/facts.yaml) `NKC-1`, [1260](dct4/1260-nkw1/facts.yaml) `NKW-1`, [2220](dct4/2220-rh40/facts.yaml) `RH-40`, [2220](dct4/2220-rh42/facts.yaml) `RH-42` and 39 more |
| monochrome 84 x 24 (a cover display) | `dct4` |  |  | the main display, by its raster | 2 | — | [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1` |
| monochrome 96 x 65 | `dct4` |  |  | the main display, by its raster | 27 | — | [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1100](dct4/1100-rh36/facts.yaml) `RH-36`, [1100](dct4/1100-rh38/facts.yaml) `RH-38`, [1101](dct4/1101-rh75/facts.yaml) `RH-75` and 23 more |
| monochrome 96 x 68 | `dct4` |  |  | the main display, by its raster | 10 | — | [1110](dct4/1110-rh69/facts.yaml) `RH-69`, [1110](dct4/1110-rh70/facts.yaml) `RH-70`, [1112](dct4/1112-rh92/facts.yaml) `RH-92`, [1112](dct4/1112-rh93/facts.yaml) `RH-93` and 6 more |
| colour 96 x 65 | `dct4` |  |  | the main display, by its raster | 8 | — | [3510i](dct4/3510i-rh9/facts.yaml) `RH-9`, [3520](dct4/3520-rh21/facts.yaml) `RH-21`, [3560](dct4/3560-rh14/facts.yaml) `RH-14`, [3586](dct4/3586-rh44/facts.yaml) `RH-44` and 4 more |
| colour 96 x 68 (98 x 70 glass) | `dct4` |  |  | the main display, by its raster | 6 | — | [1208](dct4/1208-rh105/facts.yaml) `RH-105`, [1208b](dct4/1208b-rh106/facts.yaml) `RH-106`, [1600](dct4/1600-rh64/facts.yaml) `RH-64`, [1600b](dct4/1600b-rh65/facts.yaml) `RH-65` and 2 more |
| colour 128 x 128 (130 x 130 glass) | `dct4` |  |  | the main display, by its raster — a panel of this raster on another interface is another item: the 6230's and 6230b's, Sharp's or Seiko's controller on TIKU's 8-bit parallel display port, are display-dif-parallel and the driver lcd-color-lr38860 | 53 | — | [2255](dct4/2255-rm97/facts.yaml) `RM-97`, [2600](dct4/2600-rh59/facts.yaml) `RH-59`, [2600b](dct4/2600b-rh60/facts.yaml) `RH-60`, [2610](dct4/2610-rh86/facts.yaml) `RH-86` and 49 more |
| colour 128 x 160 (132 x 162 glass) | `dct4` `bb5` |  |  | the main display, by its raster | 86 | — | [1650](dct4/1650-rm305/facts.yaml) `RM-305`, [1650b](dct4/1650b-rm306/facts.yaml) `RM-306`, [1661](dct4/1661-rh121/facts.yaml) `RH-121`, [1662](dct4/1662-rh122/facts.yaml) `RH-122` and 82 more |
| colour 176 x 208 | `dct4` `bb5` |  |  | the main display, by its raster | 23 | — | [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [3250](bb5/3250-rm38/facts.yaml) `RM-38`, [3600](dct4/3600-nhm10/facts.yaml) `NHM-10`, [3650](dct4/3650-nhl8/facts.yaml) `NHL-8` and 19 more |
| colour 208 x 208 | `dct4` `bb5` |  |  | the main display, by its raster | 5 | — | [5500 Sport](bb5/5500-sport-rm86/facts.yaml) `RM-86`, [6230i](dct4/6230i-rm72/facts.yaml) `RM-72`, [8800](dct4/8800-rm13/facts.yaml) `RM-13`, [8800 Sirocco](dct4/8800-sirocco-rm165/facts.yaml) `RM-165` and 1 more |
| colour 208 x 104 | `dct4` |  |  | the main display, by its raster | 2 | — | [7280](dct4/7280-rm14/facts.yaml) `RM-14`, [7380](dct4/7380-rm111/facts.yaml) `RM-111` |
| colour 240 x 320 | `dct4` `bb5` |  |  | the main display, by its raster | 108 | — | [2700 classic](bb5/2700-classic-rm561/facts.yaml) `RM-561`, [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578`, [3120 classic](bb5/3120-classic-rm364/facts.yaml) `RM-364` and 104 more |
| colour 640 x 200 | `dct4` |  |  | the main display, by its raster | 5 | — | [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4`, [9300i](dct4/9300i-ra8/facts.yaml) `RA-8`, [9500](dct4/9500-ra2/facts.yaml) `RA-2` and 1 more |
| colour 640 x 320 | `dct4` |  |  | the main display, by its raster | 1 | — | [7710](dct4/7710-rm12/facts.yaml) `RM-12` |
| a display the documents read do not size | `dct4` |  |  | the main display, by its raster | 5 | — | [30](dct4/30-tme3/facts.yaml) `TME-3`, [31](dct4/31-tme4/facts.yaml) `TME-4`, [32](dct4/32-dtx3/facts.yaml) `DTX-3`, [810](dct4/810-tfe4r/facts.yaml) `TFE-4R` and 1 more |
| a second display | `dct4` `bb5` |  |  | a cover or outer display beside the main one | 34 | — | [2366i](dct4/2366i-rm155/facts.yaml) `RM-155`, [2660](dct4/2660-rm292/facts.yaml) `RM-292`, [2660](dct4/2660-rm293/facts.yaml) `RM-293`, [2720 fold](dct4/2720-fold-rm519/facts.yaml) `RM-519` and 30 more |
| the Haze display interface chip | `dct4` |  |  | an ASIC between the UPP and a QVGA or 128 x 160 panel on the late Series 40 phones | 6 | — | [2680 slide](dct4/2680-slide-rm392/facts.yaml) `RM-392`, [2680 slide](dct4/2680-slide-rm393/facts.yaml) `RM-393`, [5000](dct4/5000-rm362/facts.yaml) `RM-362`, [5000](dct4/5000-rm363/facts.yaml) `RM-363` and 2 more |
| a panel on the 8-bit parallel display interface (DIF) | `dct4` |  |  | TIKU's and WD2's display interface: an 8-bit parallel bus, a tearing line | 20 | — | [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [6170](dct4/6170-rm47/facts.yaml) `RM-47`, [6170b](dct4/6170b-rm48/facts.yaml) `RM-48`, [6230](dct4/6230-rh12/facts.yaml) `RH-12` and 16 more |
| colour 320 x 240 (landscape) | `bb5` |  |  | a landscape QVGA panel | 50 | — | [5300](bb5/5300-rm146/facts.yaml) `RM-146`, [5300](bb5/5300-rm147/facts.yaml) `RM-147`, [5320 XpressMusic](bb5/5320-xpressmusic-rm409/facts.yaml) `RM-409`, [5320 XpressMusic](bb5/5320-xpressmusic-rm416/facts.yaml) `RM-416` and 46 more |
| colour 352 x 416 | `bb5` |  |  | a 352 x 416 panel (the N80, E60, E90 lines) | 4 | — | [E60](bb5/e60-rm49/facts.yaml) `RM-49`, [E70](bb5/e70-rm10/facts.yaml) `RM-10`, [N80](bb5/n80-rm92/facts.yaml) `RM-92`, [N90](bb5/n90-rm42/facts.yaml) `RM-42` |
| colour 640 x 360 (nHD) | `bb5` |  |  | an nHD panel of the S60 5th and Symbian^3 phones | 18 | — | [5230](bb5/5230-rm588/facts.yaml) `RM-588`, [5250](bb5/5250-rm684/facts.yaml) `RM-684`, [5530 XpressMusic](bb5/5530-xpressmusic-rm504/facts.yaml) `RM-504`, [5800 XpressMusic](bb5/5800-xpressmusic-rm356/facts.yaml) `RM-356` and 14 more |
| colour 320 x 480 (HVGA) | `bb5` |  |  | an HVGA panel (the 6260 slide) | 1 | — | [6260 slide](bb5/6260-slide-rm368/facts.yaml) `RM-368` |
| colour 800 x 352 | `bb5` |  |  | the E90's inner display | 1 | — | [E90](bb5/e90-ra6/facts.yaml) `RA-6` |
| Epson S1D13742 / 13743 / 13745 / 13747 display controllers | `bb5` | S1D13742, S1D13743, S1D13745, S1D13747 (Hurricane) |  | a display controller with the frame memory, between the processor (MeSSI, LoSSI, ViSSI) and a panel without one | 17 | — | [5730 XpressMusic](bb5/5730-xpressmusic-rm465/facts.yaml) `RM-465`, [6210 Navigator](bb5/6210-navigator-rm367/facts.yaml) `RM-367`, [6220 classic](bb5/6220-classic-rm328/facts.yaml) `RM-328`, [E60](bb5/e60-rm49/facts.yaml) `RM-49` and 13 more |
| Epson S1D13771 graphics engine | `bb5` | S1D13771 |  | a graphics engine and TV-out encoder fed over MeSSI (5800, N79, N85, N86, 3600 slide) | 12 | — | [3600 slide](bb5/3600-slide-rm352/facts.yaml) `RM-352`, [5610 XpressMusic](bb5/5610-xpressmusic-rm279/facts.yaml) `RM-279`, [5800 XpressMusic](bb5/5800-xpressmusic-rm356/facts.yaml) `RM-356`, [6220 classic](bb5/6220-classic-rm328/facts.yaml) `RM-328` and 8 more |
| monochrome 96 x 60 | `dct3` |  |  | the 6210's and 6250's panel | 2 | — | [6210](dct3/6210-npe3/facts.yaml) `NPE-3`, [6250](dct3/6250-nhm3/facts.yaml) `NHM-3` |
| monochrome 640 x 200 | `dct3` |  |  | the 9110's PDA display — the panel of the 9110's PDA side | 1 | — | [9110](dct3/9110-rae2/facts.yaml) `RAE-2` |

### Display drivers the builds name

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| driver lcd_color_amazon | `dct4` |  |  | a display driver the builds name: the controller it drives | 15 | — | [2610](dct4/2610-rh86/facts.yaml) `RH-86`, [2610](dct4/2610-rh87/facts.yaml) `RH-87`, [2626](dct4/2626-rm291/facts.yaml) `RM-291`, [3220](dct4/3220-rh37/facts.yaml) `RH-37` and 11 more |
| driver lcd_color_lds171 | `dct4` |  |  | a display driver the builds name: the controller it drives | 5 | — | [3510i](dct4/3510i-rh9/facts.yaml) `RH-9`, [3520](dct4/3520-rh21/facts.yaml) `RH-21`, [3560](dct4/3560-rh14/facts.yaml) `RH-14`, [3595](dct4/3595-npm10/facts.yaml) `NPM-10` and 1 more |
| driver lcd_color_lds172 | `dct4` |  |  | a display driver the builds name: the controller it drives | 23 | — | [3100](dct4/3100-rh19/facts.yaml) `RH-19`, [3100b](dct4/3100b-rh50/facts.yaml) `RH-50`, [3108](dct4/3108-rh6/facts.yaml) `RH-6`, [3300](dct4/3300-nem1/facts.yaml) `NEM-1` and 19 more |
| driver lcd_color_lq020b8ds01 | `dct4` |  |  | a display driver the builds name: the controller it drives | 1 | — | [7600](dct4/7600-nmm3/facts.yaml) `NMM-3` |
| driver lcd_color_lr38860 | `dct4` |  |  | a display driver the builds name: the controller it drives | 2 | — | [6230](dct4/6230-rh12/facts.yaml) `RH-12`, [6230b](dct4/6230b-rh28/facts.yaml) `RH-28` |
| driver lcd_color_s6b33a3 | `dct4` |  |  | a display driver the builds name: the controller it drives | 5 | — | [3510i](dct4/3510i-rh9/facts.yaml) `RH-9`, [3520](dct4/3520-rh21/facts.yaml) `RH-21`, [3560](dct4/3560-rh14/facts.yaml) `RH-14`, [3595](dct4/3595-npm10/facts.yaml) `NPM-10` and 1 more |
| driver lcd_color_sed15f5 | `dct4` |  |  | a display driver the builds name: the controller it drives | 2 | — | [6650](dct4/6650-nhm1/facts.yaml) `NHM-1`, [6651](dct4/6651-nmm1/facts.yaml) `NMM-1` |
| driver lcd_color_sed15g10 | `dct4` |  |  | a display driver the builds name: the controller it drives | 9 | — | [3300](dct4/3300-nem1/facts.yaml) `NEM-1`, [3300b](dct4/3300b-nem2/facts.yaml) `NEM-2`, [6100](dct4/6100-npl2/facts.yaml) `NPL-2`, [6500](dct4/6500-nhl6u/facts.yaml) `NHL-6U` and 5 more |
| driver lcd_color_sed15g10ito | `dct4` |  |  | a display driver the builds name: the controller it drives | 17 | — | [3100](dct4/3100-rh19/facts.yaml) `RH-19`, [3100b](dct4/3100b-rh50/facts.yaml) `RH-50`, [3108](dct4/3108-rh6/facts.yaml) `RH-6`, [5100](dct4/5100-npm6/facts.yaml) `NPM-6` and 13 more |
| driver lcd_color_sed15g14 | `dct4` |  |  | a display driver the builds name: the controller it drives | 5 | — | [3510i](dct4/3510i-rh9/facts.yaml) `RH-9`, [3520](dct4/3520-rh21/facts.yaml) `RH-21`, [3560](dct4/3560-rh14/facts.yaml) `RH-14`, [3595](dct4/3595-npm10/facts.yaml) `NPM-10` and 1 more |
| driver lcd_color_siriustwin | `dct4` |  |  | a display driver the builds name: the controller it drives | 1 | — | [7200](dct4/7200-rh23/facts.yaml) `RH-23` |
| driver lcd_color_x4 | `dct4` |  |  | a display driver the builds name: the controller it drives | 18 | — | [3100](dct4/3100-rh19/facts.yaml) `RH-19`, [3100b](dct4/3100b-rh50/facts.yaml) `RH-50`, [3108](dct4/3108-rh6/facts.yaml) `RH-6`, [3300](dct4/3300-nem1/facts.yaml) `NEM-1` and 14 more |
| driver lcd_fds0242 | `dct4` |  |  | a display driver the builds name: the controller it drives | 2 | — | [3510](dct4/3510-nhm8/facts.yaml) `NHM-8`, [6310](dct4/6310-npe4/facts.yaml) `NPE-4` |
| driver lcd_om4073 | `dct4` |  |  | a display driver the builds name: the controller it drives | 2 | — | [8310](dct4/8310-nhm7/facts.yaml) `NHM-7`, [8390](dct4/8390-nsb8/facts.yaml) `NSB-8` |
| driver lcd_om6211 | `dct4` |  |  | a display driver the builds name: the controller it drives | 9 | — | [1220](dct4/1220-nkc1/facts.yaml) `NKC-1`, [1260](dct4/1260-nkw1/facts.yaml) `NKW-1`, [2220](dct4/2220-rh40/facts.yaml) `RH-40`, [2220](dct4/2220-rh42/facts.yaml) `RH-42` and 5 more |
| driver lcd_om6218 | `dct4` |  |  | a display driver the builds name: the controller it drives | 4 | — | [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1100](dct4/1100-rh36/facts.yaml) `RH-36`, [1100](dct4/1100-rh38/facts.yaml) `RH-38`, [1101](dct4/1101-rh75/facts.yaml) `RH-75` |
| driver lcd_pcf8814 | `dct4` |  |  | a display driver the builds name: the controller it drives | 2 | — | [3510](dct4/3510-nhm8/facts.yaml) `NHM-8`, [3590](dct4/3590-npm8/facts.yaml) `NPM-8` |
| driver lcd_s6b0727 | `dct4` |  |  | a display driver the builds name: the controller it drives | 4 | — | [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1100](dct4/1100-rh36/facts.yaml) `RH-36`, [1100](dct4/1100-rh38/facts.yaml) `RH-38`, [1101](dct4/1101-rh75/facts.yaml) `RH-75` |
| driver lcd_s6b0727x | `dct4` |  |  | a display driver the builds name: the controller it drives | 2 | — | [3510](dct4/3510-nhm8/facts.yaml) `NHM-8`, [3590](dct4/3590-npm8/facts.yaml) `NPM-8` |
| driver lcd_sed15a5 | `dct4` |  |  | a display driver the builds name: the controller it drives | 11 | — | [1220](dct4/1220-nkc1/facts.yaml) `NKC-1`, [1260](dct4/1260-nkw1/facts.yaml) `NKW-1`, [2220](dct4/2220-rh40/facts.yaml) `RH-40`, [2220](dct4/2220-rh42/facts.yaml) `RH-42` and 7 more |
| driver lcd_sed15b0 | `dct4` |  |  | a display driver the builds name: the controller it drives | 7 | — | [3510](dct4/3510-nhm8/facts.yaml) `NHM-8`, [3590](dct4/3590-npm8/facts.yaml) `NPM-8`, [6310](dct4/6310-npe4/facts.yaml) `NPE-4`, [6340](dct4/6340-npm2nx/facts.yaml) `NPM-2NX` and 3 more |
| driver lcd_sed15g0 | `dct4` |  |  | a display driver the builds name: the controller it drives | 6 | — | [6620](dct4/6620-nhl12/facts.yaml) `NHL-12`, [7710](dct4/7710-rm12/facts.yaml) `RM-12`, [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4` and 2 more |
| driver lcd_ste6596 | `dct4` |  |  | a display driver the builds name: the controller it drives | 4 | — | [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1100](dct4/1100-rh36/facts.yaml) `RH-36`, [1100](dct4/1100-rh38/facts.yaml) `RH-38`, [1101](dct4/1101-rh75/facts.yaml) `RH-75` |
| driver lcd_twin_qvga | `dct4` |  |  | a display driver the builds name: the controller it drives | 1 | — | [8800 Sirocco](dct4/8800-sirocco-rm165/facts.yaml) `RM-165` |
| driver lcd_twin_s6b0727x | `dct4` |  |  | a display driver the builds name: the controller it drives | 1 | — | [7200](dct4/7200-rh23/facts.yaml) `RH-23` |
| driver lcd_twin_uppsuez | `dct4` |  |  | a display driver the builds name: the controller it drives | 4 | — | [6060](dct4/6060-rh73/facts.yaml) `RH-73`, [6060](dct4/6060-rh97/facts.yaml) `RH-97`, [6061](dct4/6061-rh74/facts.yaml) `RH-74`, [6061](dct4/6061-rh98/facts.yaml) `RH-98` |

### Other drivers the builds name

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| driver ollie | `dct4` |  |  | the Bluetooth driver the builds of eighteen product types name | 18 | — | [1220](dct4/1220-nkc1/facts.yaml) `NKC-1`, [1260](dct4/1260-nkw1/facts.yaml) `NKW-1`, [2220](dct4/2220-rh40/facts.yaml) `RH-40`, [2220](dct4/2220-rh42/facts.yaml) `RH-42` and 14 more |
| driver lprf | `dct4` |  |  | the earlier Bluetooth driver (two product types) | 2 | — | [3300](dct4/3300-nem1/facts.yaml) `NEM-1`, [3300b](dct4/3300b-nem2/facts.yaml) `NEM-2` |
| driver cam_ccp | `dct4` |  |  | TIKU's camera driver on the compact camera port | 5 | — | [6230](dct4/6230-rh12/facts.yaml) `RH-12`, [6230b](dct4/6230b-rh28/facts.yaml) `RH-28`, [6650](dct4/6650-nhm1/facts.yaml) `NHM-1`, [6651](dct4/6651-nmm1/facts.yaml) `NMM-1` and 1 more |
| driver kasumi | `dct4` `bb5` |  |  | the WCDMA cipher accelerator's driver: the three WCDMA product types of DCT-4 and the WCDMA builds of BB5 name it | 38 | — | [6151](bb5/6151-rm200/facts.yaml) `RM-200`, [6233](bb5/6233-rm145/facts.yaml) `RM-145`, [6234](bb5/6234-rm123/facts.yaml) `RM-123`, [6280](bb5/6280-rm78/facts.yaml) `RM-78` and 34 more |

### Camera modules

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| CIF module VV6450 behind the STV0900 | `dct4` | VV6450 | 4858003, 4858021 | the CIF sensor module the STV0900 drives | 10 | — | [3200](dct4/3200-rh30/facts.yaml) `RH-30`, [5140](dct4/5140-npl4/facts.yaml) `NPL-4`, [5140](dct4/5140-npl5/facts.yaml) `NPL-5`, [5140i](dct4/5140i-rm104/facts.yaml) `RM-104` and 6 more |
| SMIA and SMOP modules (VS6560, VS6650, VW6558, SMIA65, SMIA95) | `dct4` | VS6560, VS6650, VW6558, SMIA65 VGA, SMIA95 | 4858023, 4858128, 4858010, 4858040, 4858055, 4858046, 4858048 | sensor modules on a serial camera port behind an accelerator | 19 | — | [1680 classic](dct4/1680-classic-rm395/facts.yaml) `RM-395`, [2220 slide](dct4/2220-slide-rm590/facts.yaml) `RM-590`, [2220 slide](dct4/2220-slide-rm591/facts.yaml) `RM-591`, [2320 classic](dct4/2320-classic-rm514/facts.yaml) `RM-514` and 15 more |
| raw sensor modules on CCP (TCM8100MD, TCM8002MD, VV6652) | `dct4` | TCM8100MD, TCM8002MD, VV6652 | 4858009, 4858025, 4858013, 4858001 | a sensor module read raw over the compact camera port by the SoC (TIKU, WD2) | 10 | — | [6170](dct4/6170-rm47/facts.yaml) `RM-47`, [6170b](dct4/6170b-rm48/facts.yaml) `RM-48`, [6230](dct4/6230-rh12/facts.yaml) `RH-12`, [6230b](dct4/6230b-rh28/facts.yaml) `RH-28` and 6 more |
| a sensor on the OMAP1510's camera port | `dct4` |  |  | the application side's parallel camera interface | 5 | — | [6620](dct4/6620-nhl12/facts.yaml) `NHL-12`, [7710](dct4/7710-rm12/facts.yaml) `RM-12`, [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4` and 1 more |

### Camera and cipher accelerators

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| STV0900 camera accelerator | `dct4` | STV0900 V3.2, STV0900BE | 4370955, 4377033 | a camera hardware accelerator between the UPP display and camera serial lines and the sensor (JPEG) | 26 | — | [3200](dct4/3200-rh30/facts.yaml) `RH-30`, [3200](dct4/3200-rh31/facts.yaml) `RH-31`, [3205](dct4/3205-rm11/facts.yaml) `RM-11`, [3220](dct4/3220-rh37/facts.yaml) `RH-37` and 22 more |
| STV0975 / STV0976 camera processor | `dct4` | STV0975N, STV0976 | 4377180, 4377257 | the camera processor of the late Series 40 phones | 13 | — | [1680 classic](dct4/1680-classic-rm395/facts.yaml) `RM-395`, [1681 classic](dct4/1681-classic-rh118/facts.yaml) `RH-118`, [2220 slide](dct4/2220-slide-rm590/facts.yaml) `RM-590`, [2220 slide](dct4/2220-slide-rm591/facts.yaml) `RM-591` and 9 more |
| STV0984 camera processor | `dct4` `bb5` |  |  | the camera processor of the 2-megapixel phones | 54 | — | [3110 classic](bb5/3110-classic-rm237/facts.yaml) `RM-237`, [3500 classic](bb5/3500-classic-rm272/facts.yaml) `RM-272`, [3500 classic](bb5/3500-classic-rm273/facts.yaml) `RM-273`, [5300](bb5/5300-rm146/facts.yaml) `RM-146` and 50 more |
| S5C7338 camera accelerator | `dct4` |  |  | a camera accelerator read on six product types | 6 | — | [2630](dct4/2630-rm298/facts.yaml) `RM-298`, [2630](dct4/2630-rm299/facts.yaml) `RM-299`, [2760](dct4/2760-rm258/facts.yaml) `RM-258`, [5000](dct4/5000-rm362/facts.yaml) `RM-362` and 2 more |
| STV0986 camera processor | `bb5` | STV0986 |  | an imaging processor between the sensor and the host (N75, N92, E-series) | 8 | — | [6760 slide](bb5/6760-slide-rm573/facts.yaml) `RM-573`, [E63](bb5/e63-rm437/facts.yaml) `RM-437`, [E66](bb5/e66-rm343/facts.yaml) `RM-343`, [E66](bb5/e66-rm345/facts.yaml) `RM-345` and 4 more |
| TI OMAP-DM290 ('GoldenEye') | `bb5` | OMAP-DM290, GoldenEye |  | an imaging DSP with its own SDRAM, taking its code from the host over SPI (N73, N80, N95, N82, 6233, 7390) | 13 | its program host-loaded; at SPI for its code and control; the camera ports; needed for the camera | [6233](bb5/6233-rm145/facts.yaml) `RM-145`, [6234](bb5/6234-rm123/facts.yaml) `RM-123`, [6280](bb5/6280-rm78/facts.yaml) `RM-78`, [7390](bb5/7390-rm140/facts.yaml) `RM-140` and 9 more |
| TI DM299 / DM500 / DM501x ('Julie') | `bb5` | DM299, OMAP-DM500, DM5001D, DM5011, DM5012, DM-510, Julie, Xena |  | imaging DSPs taking their code from the host over SPI (N78, 5800, N79, N85, N86, 8800 Arte, 6303 classic and others) | 34 | its program host-loaded; at SPI for its code and control; the camera ports; needed for the camera | [3120 classic](bb5/3120-classic-rm364/facts.yaml) `RM-364`, [3120 classic](bb5/3120-classic-rm365/facts.yaml) `RM-365`, [3120 classic](bb5/3120-classic-rm366/facts.yaml) `RM-366`, [3600 slide](bb5/3600-slide-rm352/facts.yaml) `RM-352` and 30 more |
| Broadcom BCM2727B multimedia processor | `bb5` | BCM2727B, IVE |  | the Symbian^3 phones' graphics and camera engine with its own SDRAM and crystal: it owns the display (DSI), the cameras, TV-out and HDMI; a second processor with its own program, not an OS node | 6 | its program unknown; at MeSSI-16 from the engine; DSI to the panel, the cameras' ports, TV-out and HDMI; needed for the display, the cameras, TV-out and HDMI | [C6-01](bb5/c6-01-rm718/facts.yaml) `RM-718`, [C7-00](bb5/c7-00-rm675/facts.yaml) `RM-675`, [E6-00](bb5/e6-00-rm609/facts.yaml) `RM-609`, [E7-00](bb5/e7-00-rm626/facts.yaml) `RM-626` and 2 more |

### Bluetooth

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| BT102 module (BlueCore2) | `dct4` | BT102, BC02-ROM, bc02.ldd |  | a Bluetooth module on a UART with PCM audio lines (LPRF) | 27 | its program unknown; at a UART, with PCM audio lines; needed for Bluetooth | [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1`, [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [6260](dct4/6260-rm25/facts.yaml) `RM-25` and 23 more |
| BT202 module (BlueCore3 ROM) | `dct4` `bb5` | BT202, BC313143E11, BC213143A |  | a Bluetooth module on a UART, or a bare CSR chip: the BT202 module (a BlueCore3 ROM part, BC313143E11), and the BlueCore2 BC213143A — the 6230's chip up to HWID 0700 is the BlueCore2 BC213143A (its parts.bluetooth), not a BlueCore3 | 30 | its program on-chip; at a UART, with PCM audio lines; needed for Bluetooth | [3650](dct4/3650-nhl8/facts.yaml) `NHL-8`, [6021](dct4/6021-rm94/facts.yaml) `RM-94`, [6230](dct4/6230-rh12/facts.yaml) `RH-12`, [6230b](dct4/6230b-rh28/facts.yaml) `RH-28` and 26 more |
| BlueCore4 ROM | `dct4` `bb5` |  |  | a Bluetooth chip on a UART | 57 | its program on-chip; at a UART, with PCM audio lines; needed for Bluetooth | [2366i](dct4/2366i-rm155/facts.yaml) `RM-155`, [3109 classic](bb5/3109-classic-rm274/facts.yaml) `RM-274`, [3110 classic](bb5/3110-classic-rm237/facts.yaml) `RM-237`, [3120 classic](bb5/3120-classic-rm364/facts.yaml) `RM-364` and 53 more |
| TJA4 Bluetooth module | `dct4` |  |  | the 6230i's Bluetooth module | 11 | its program unknown; at a UART, with PCM audio lines; needed for Bluetooth | [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [6230](dct4/6230-rh12/facts.yaml) `RH-12`, [6230b](dct4/6230b-rh28/facts.yaml) `RH-28`, [6230i](dct4/6230i-rm72/facts.yaml) `RM-72` and 7 more |
| BRF6150 | `dct4` `bb5` |  |  | a Bluetooth chip of the later TIKU boards and of the BB5 boards of the same years | 13 | its program unknown; at a UART, with PCM audio lines; needed for Bluetooth | [6230i](dct4/6230i-rm72/facts.yaml) `RM-72`, [6265](dct4/6265-rm66/facts.yaml) `RM-66`, [9300i](dct4/9300i-ra8/facts.yaml) `RA-8`, [E60](bb5/e60-rm49/facts.yaml) `RM-49` and 9 more |
| LMBTB016 module | `dct4` |  |  | a Bluetooth module read on five product types | 5 | its program unknown; at a UART, with PCM audio lines; needed for Bluetooth | [3600](dct4/3600-nhm10/facts.yaml) `NHM-10`, [3650](dct4/3650-nhl8/facts.yaml) `NHL-8`, [6600](dct4/6600-nhl10/facts.yaml) `NHL-10`, [N-Gage QD](dct4/n-gage-qd-rh29/facts.yaml) `RH-29` and 1 more |
| BCM2048 (Bluetooth and FM) | `dct4` `bb5` |  |  | one chip for Bluetooth and the FM receiver on the late Series 40 phones | 65 | its program unknown; at a UART, with PCM audio lines; I2C for its FM side; needed for Bluetooth and the FM radio | [2320 classic](dct4/2320-classic-rm514/facts.yaml) `RM-514`, [2320 classic](dct4/2320-classic-rm515/facts.yaml) `RM-515`, [2323 classic](dct4/2323-classic-rm543/facts.yaml) `RM-543`, [2330 classic](dct4/2330-classic-rm512/facts.yaml) `RM-512` and 61 more |
| TI BL6450 (Bluetooth and FM) | `bb5` | BL6450 |  | a Bluetooth and FM radio chip | 5 | its program unknown; at a UART, with PCM audio lines; I2C for its FM side; needed for Bluetooth and the FM radio | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578`, [7020](bb5/7020-rm497/facts.yaml) `RM-497`, [X2-00](bb5/x2-00-rm618/facts.yaml) `RM-618` and 1 more |
| CSR BlueCore7 (BC7820, with FM) | `bb5` | BC7820, BC7-FM |  | a Bluetooth and FM radio chip | 2 | its program unknown; at a UART, with PCM audio lines; I2C for its FM side; needed for Bluetooth and the FM radio | [C2-01](bb5/c2-01-rm721/facts.yaml) `RM-721`, [C2-01](bb5/c2-01-rm722/facts.yaml) `RM-722` |
| BTHFM Bluetooth and FM module | `bb5` | BTHFM1.0 |  | a Bluetooth and FM module (BTHFM1.0) | 87 | its program unknown; at a UART, with PCM audio lines; I2C for its FM side; needed for Bluetooth and the FM radio | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578`, [3710 fold](bb5/3710-fold-rm509/facts.yaml) `RM-509`, [3710 fold](bb5/3710-fold-rm510/facts.yaml) `RM-510` and 83 more |

### FM receivers

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| TEA5767 FM receiver | `dct4` | TEA5767HN |  | an FM stereo receiver on a three-wire or I2C bus | 34 | — | [2300](dct4/2300-rm4/facts.yaml) `RM-4`, [2300](dct4/2300-rm5/facts.yaml) `RM-5`, [3200](dct4/3200-rh30/facts.yaml) `RH-30`, [3200](dct4/3200-rh31/facts.yaml) `RH-31` and 30 more |
| TEA5757 AM/FM receiver | `dct4` |  | 4341023 | the earlier AM/FM receiver (LQFP48), used as a mono FM receiver: a serial control bus on UPP general-purpose pins with a 75 kHz reference from the UPP, its audio into the UEM's third microphone input; not the TEA5767 of the later phones | 3 | — | [6510](dct4/6510-npm9/facts.yaml) `NPM-9`, [6590](dct4/6590-nsm9dx/facts.yaml) `NSM-9DX`, [8310](dct4/8310-nhm7/facts.yaml) `NHM-7` |
| TEA5761 / TEA5760 FM receiver | `dct4` `bb5` | TEA5761UK, TEA5760 |  | the later FM receiver | 63 | — | [1650](dct4/1650-rm305/facts.yaml) `RM-305`, [1650b](dct4/1650b-rm306/facts.yaml) `RM-306`, [2255](dct4/2255-rm97/facts.yaml) `RM-97`, [2310](dct4/2310-rm189/facts.yaml) `RM-189` and 59 more |
| TEA5777 AM/FM receiver | `dct4` | TEA5777 Nectar |  | an AM and FM receiver (the 2300) | 2 | — | [2300](dct4/2300-rm4/facts.yaml) `RM-4`, [2300](dct4/2300-rm5/facts.yaml) `RM-5` |
| Si4713 FM transmitter | `bb5` | Si4713 |  | an FM transmitter on I2C | 7 | — | [N78](bb5/n78-rm235/facts.yaml) `RM-235`, [N78](bb5/n78-rm342/facts.yaml) `RM-342`, [N79](bb5/n79-rm348/facts.yaml) `RM-348`, [N85](bb5/n85-rm333/facts.yaml) `RM-333` and 3 more |

### IrDA

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| RPM960 IrDA transceiver | `dct4` | RPM960-H7E3A, RPM960-H14E3A |  | an IrDA transceiver module on the SoC's IR block | 18 | — | [3200](dct4/3200-rh30/facts.yaml) `RH-30`, [3200](dct4/3200-rh31/facts.yaml) `RH-31`, [6020](dct4/6020-rm30/facts.yaml) `RM-30`, [6020b](dct4/6020b-rm31/facts.yaml) `RM-31` and 14 more |
| other IrDA transceivers (TFDU5102, CIM-50M5A, TFBS5607) | `dct3` `dct4` `bb5` | TFDU5102, TFDU5103, CIM-50M5A, CIM-51M5, CIM-93M4, TFBS5607 |  | IrDA transceiver modules of other makers | 73 | — | [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [3600](dct4/3600-nhm10/facts.yaml) `NHM-10`, [3650](dct4/3650-nhl8/facts.yaml) `NHL-8`, [5100](dct4/5100-npm6/facts.yaml) `NPM-6` and 69 more |

### USB

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| ISP1182 USB device controller | `dct4` |  |  | a USB device controller on the memory bus (WD2) | 6 | — | [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [6260](dct4/6260-rm25/facts.yaml) `RM-25`, [6670](dct4/6670-rh67/facts.yaml) `RH-67`, [6670b](dct4/6670b-rh68/facts.yaml) `RH-68` and 2 more |
| the SoC's USB function controller (W2FC) | `dct4` |  |  | TIKU's and the OMAP's own USB device block | 8 | — | [6111](dct4/6111-rm82/facts.yaml) `RM-82`, [6170](dct4/6170-rm47/facts.yaml) `RM-47`, [6170b](dct4/6170b-rm48/facts.yaml) `RM-48`, [6230](dct4/6230-rh12/facts.yaml) `RH-12` and 4 more |
| NUT / CP2137 USB and FBUS transceiver | `dct4` | NUT, CP2137 | 4370961 | the transceiver between the system connector and TIKU's USB function controller (W2FC), on the board (N100 or N2000 by the parts lists); its USB pins are shared with FBUS — all thirteen product types that list it carry it on their board | 13 | — | [3152](dct4/3152-rm61/facts.yaml) `RM-61`, [3155](dct4/3155-rm41/facts.yaml) `RM-41`, [6111](dct4/6111-rm82/facts.yaml) `RM-82`, [6170](dct4/6170-rm47/facts.yaml) `RM-47` and 9 more |
| a high-speed USB transceiver on ULPI (ISP1504 / ISP1704 / ISP1707) | `bb5` | ISP1504, ISP1704, ISP1707 |  | the high-speed USB PHY of the later phones, the controller in the engine or the application processor | 37 | — | [5320 XpressMusic](bb5/5320-xpressmusic-rm409/facts.yaml) `RM-409`, [5320 XpressMusic](bb5/5320-xpressmusic-rm416/facts.yaml) `RM-416`, [5320 XpressMusic](bb5/5320-xpressmusic-rm417/facts.yaml) `RM-417`, [5630 XpressMusic](bb5/5630-xpressmusic-rm431/facts.yaml) `RM-431` and 33 more |
| ISP1302 USB transceiver | `bb5` | ISP1302 |  | a discrete full-speed USB transceiver on I2C (8800 Arte) | 6 | — | [6500 classic](bb5/6500-classic-rm265/facts.yaml) `RM-265`, [6600 fold](bb5/6600-fold-rm325/facts.yaml) `RM-325`, [6600 slide](bb5/6600-slide-rm414/facts.yaml) `RM-414`, [6600i slide](bb5/6600i-slide-rm570/facts.yaml) `RM-570` and 2 more |

### GPS

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| TWL5001 GPS baseband and TRF5101 receiver | `dct4` |  |  | the GPS engine of the CDMA "i" models | 10 | — | [2115i](dct4/2115i-rh66/facts.yaml) `RH-66`, [2125](dct4/2125-rh71/facts.yaml) `RH-71`, [2270](dct4/2270-rh3p/facts.yaml) `RH-3P`, [2285](dct4/2285-rh3/facts.yaml) `RH-3` and 6 more |
| GPS5300 / GPS5350 | `bb5` | GPS5300, GPS5350 |  | a GPS receiver on the engine's I2C | 53 | its program unknown; at the engine's I2C; needed for positioning | [3555](bb5/3555-rm527/facts.yaml) `RM-527`, [3710 fold](bb5/3710-fold-rm509/facts.yaml) `RM-509`, [3710 fold](bb5/3710-fold-rm510/facts.yaml) `RM-510`, [5230](bb5/5230-rm588/facts.yaml) `RM-588` and 49 more |

### Audio amplifiers and codecs

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| LM4855 stereo amplifier | `dct4` | LM4855ITLX, driver lm4851 | 4341417, 4341659 | a stereo and hands-free amplifier with a control bus — the 6220 and the 6610i carry it, and their builds name a driver lm4851 | 25 | — | [3200](dct4/3200-rh30/facts.yaml) `RH-30`, [3205](dct4/3205-rm11/facts.yaml) `RM-11`, [5100](dct4/5100-npm6/facts.yaml) `NPM-6`, [5100](dct4/5100-npm6x/facts.yaml) `NPM-6X` and 21 more |
| analogue speaker amplifiers (LM4890, TPA2010D1, LM4990, LM4667) | `dct4` `bb5` | LM4890, NCP2890, TPA2010D1, LM4990, LM4667 |  | mono amplifiers with an enable pin | 169 | — | [1110](dct4/1110-rh69/facts.yaml) `RH-69`, [1110](dct4/1110-rh70/facts.yaml) `RH-70`, [1112](dct4/1112-rh92/facts.yaml) `RH-92`, [1112](dct4/1112-rh93/facts.yaml) `RH-93` and 165 more |
| TLV320AIC23B audio codec | `dct3` `dct4` |  |  | a stereo codec on the application side (the OMAP phones) or beside the DA250; on the 5510 beside the DA150 | 11 | — | [3300](dct4/3300-nem1/facts.yaml) `NEM-1`, [3300b](dct4/3300b-nem2/facts.yaml) `NEM-2`, [5510](dct3/5510-npm5/facts.yaml) `NPM-5`, [6620](dct4/6620-nhl12/facts.yaml) `NHL-12` and 7 more |
| TI TLV320DAC33 / AIC33 / AIC3254 | `bb5` | TLV320DAC33, TLV320AIC33, TLV320AIC3254, DAC33, AIC33 |  | a second music path: an I2S stereo DAC or codec under I2C control, with a headphone amplifier | 31 | — | [5220 XpressMusic](bb5/5220-xpressmusic-rm410/facts.yaml) `RM-410`, [5220 XpressMusic](bb5/5220-xpressmusic-rm411/facts.yaml) `RM-411`, [5310 XpressMusic](bb5/5310-xpressmusic-rm303/facts.yaml) `RM-303`, [5310 XpressMusic](bb5/5310-xpressmusic-rm304/facts.yaml) `RM-304` and 27 more |
| TI TPA6130A2 / TPA6140A2 headphone amplifiers | `bb5` | TPA6130A2, TPA6140A2 |  | a headphone amplifier with an I2C register set (volume, enable) | 62 | — | [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578`, [3120 classic](bb5/3120-classic-rm364/facts.yaml) `RM-364`, [3120 classic](bb5/3120-classic-rm365/facts.yaml) `RM-365` and 58 more |
| COBBA | `dct3` | COBBA_GJ, COBBA_GJP, Cobba_gjp v4.1, cobba_gjp ti v1.2 twl913, COBBA_D | 4370643, 4370793, 4370753 | the DCT-3 baseband's analogue ASIC: the RF I/Q converters and the audio codec (COBBA_GJ on a parallel bus, COBBA_GJP serial, COBBA_D on the TDMA phones) | 32 | — | [2100](dct3/2100-nam2/facts.yaml) `NAM-2`, [3210](dct3/3210-nse8/facts.yaml) `NSE-8`, [3310](dct3/3310-nhm5/facts.yaml) `NHM-5`, [3330](dct3/3330-nhm6/facts.yaml) `NHM-6` and 28 more |
| CAFE | `dct3` | CAFE |  | the CDMA MAD4's front-end ASIC (audio and RF codecs, the CDMA clock PLL) | 6 | — | [5170](dct3/5170-nsd1fx/facts.yaml) `NSD-1FX`, [5170i](dct3/5170i-nsd1fw/facts.yaml) `NSD-1FW`, [5180](dct3/5180-nsd1gx/facts.yaml) `NSD-1GX`, [5180i](dct3/5180i-nsd1gw/facts.yaml) `NSD-1GW` and 2 more |

### Keyboard controllers

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| COP8 keyboard controller | `dct4` `bb5` | COP8TAB5HYQ8 |  | a microcontroller that scans a QWERTY keyboard | 8 | cop8; its program on-chip; at the application node's I2C, or pins; needed for the QWERTY keys | [9300](dct4/9300-rae6/facts.yaml) `RAE-6`, [9300b](dct4/9300b-ra4/facts.yaml) `RA-4`, [9300i](dct4/9300i-ra8/facts.yaml) `RA-8`, [9500](dct4/9500-ra2/facts.yaml) `RA-2` and 4 more |
| the fold-out keyboard's flip microcontroller | `dct4` | Flip MCU, kbd_flip (the builds' driver) |  | a microcontroller in the flip module of the fold-out keyboard phones: it scans the flip's keys (ITU-T outside, half the QWERTY inside), drives the flip's LEDs and sends key presses over a two-wire serial clock and data link to two UPP general-purpose pins; no document names the part | 5 | its program on-chip; at a two-wire serial clock and data link (FLIPCLK, FLIPDATA) to two UPP general-purpose pins; needed for the flip's keys and their lights | [6800](dct4/6800-nhl6/facts.yaml) `NHL-6`, [6800a](dct4/6800a-nsb9/facts.yaml) `NSB-9`, [6820](dct4/6820-nhl9/facts.yaml) `NHL-9`, [6820](dct4/6820-rh26/facts.yaml) `RH-26` and 1 more |
| TSC2046 touch controller | `dct4` | TSC2046IZQCR | 4341649, 434A004 | a resistive touch-screen controller with a serial interface: bit-banged over six UPP general-purpose pins on the 3108 and the 6108, on the OMAP1510's MicroWire on the 7710 | 3 | — | [3108](dct4/3108-rh6/facts.yaml) `RH-6`, [6108](dct4/6108-rh4/facts.yaml) `RH-4`, [7710](dct4/7710-rm12/facts.yaml) `RM-12` |
| LM8323 keypad controller | `bb5` | LM8323 |  | an I/O expander that scans the key matrix, on I2C | 9 | its program on-chip; at the engine's I2C; needed for the keys | [5800 XpressMusic](bb5/5800-xpressmusic-rm356/facts.yaml) `RM-356`, [6210 Navigator](bb5/6210-navigator-rm367/facts.yaml) `RM-367`, [6220 classic](bb5/6220-classic-rm328/facts.yaml) `RM-328`, [8800 Arte](bb5/8800-arte-rm233/facts.yaml) `RM-233` and 5 more |
| TSC2004 touch controller | `bb5` | TSC2004 |  | a resistive touch-screen controller on I2C (5800, N97, 5530) | 9 | — | [5230](bb5/5230-rm588/facts.yaml) `RM-588`, [5530 XpressMusic](bb5/5530-xpressmusic-rm504/facts.yaml) `RM-504`, [5800 XpressMusic](bb5/5800-xpressmusic-rm356/facts.yaml) `RM-356`, [C3-01](bb5/c3-01-rm640/facts.yaml) `RM-640` and 5 more |
| capacitive key controllers (ATtiny44, AD7142, AD7147, Quantum QT) | `bb5` | ATtiny44, AD7142, AD7147, QT12 |  | a small controller that scans capacitive keys or a scroll ring | 5 | its program on-chip; at I2C or pins; needed for capacitive keys and scroll rings | [6650 fold](bb5/6650-fold-rm400/facts.yaml) `RM-400`, [6710 Navigator](bb5/6710-navigator-rm491/facts.yaml) `RM-491`, [N85](bb5/n85-rm333/facts.yaml) `RM-333`, [N85](bb5/n85-rm334/facts.yaml) `RM-334` and 1 more |

### Sensors

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| Hall sensors (SH248CSP, TLE4917, EM0683CSP) | `dct4` `bb5` | SH248CSP, TLE4917, EM0683CSP |  | lid, slide and swivel detection | 101 | — | [2220 slide](dct4/2220-slide-rm590/facts.yaml) `RM-590`, [2220 slide](dct4/2220-slide-rm591/facts.yaml) `RM-591`, [2366i](dct4/2366i-rm155/facts.yaml) `RM-155`, [2600 classic](dct4/2600-classic-rm341/facts.yaml) `RM-341` and 97 more |
| an accelerometer (LIS302DL, LIS3LV02DQ, ADXL340) | `bb5` | LIS302DL, LIS3LV02DQ, LIS3L02, ADXL340 |  | a three-axis accelerometer on I2C or SPI | 58 | — | [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586`, [5230](bb5/5230-rm588/facts.yaml) `RM-588`, [5500 Sport](bb5/5500-sport-rm86/facts.yaml) `RM-86`, [5530 XpressMusic](bb5/5530-xpressmusic-rm504/facts.yaml) `RM-504` and 54 more |
| TSL2563 ambient light sensor | `bb5` | TSL2563 |  | an ambient light sensor on I2C | 22 | — | [5610 XpressMusic](bb5/5610-xpressmusic-rm279/facts.yaml) `RM-279`, [5630 XpressMusic](bb5/5630-xpressmusic-rm431/facts.yaml) `RM-431`, [5800 XpressMusic](bb5/5800-xpressmusic-rm356/facts.yaml) `RM-356`, [6210 Navigator](bb5/6210-navigator-rm367/facts.yaml) `RM-367` and 18 more |
| AK8974 magnetometer | `bb5` | AK8974 |  | a compass sensor on I2C | 19 | — | [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586`, [6210 Navigator](bb5/6210-navigator-rm367/facts.yaml) `RM-367`, [6710 Navigator](bb5/6710-navigator-rm491/facts.yaml) `RM-491`, [6720 classic](bb5/6720-classic-rm424/facts.yaml) `RM-424` and 15 more |
| TMP105 temperature sensor | `bb5` | TMP105 |  | a temperature sensor on I2C (N93, N95) | 4 | — | [N93](bb5/n93-rm55/facts.yaml) `RM-55`, [N93i](bb5/n93i-rm156/facts.yaml) `RM-156`, [N95](bb5/n95-rm159/facts.yaml) `RM-159`, [N95](bb5/n95-rm160/facts.yaml) `RM-160` |
| MagIC compass converter with the HMC1052L | `dct4` | MagIC, MAGIC 1.01, HMC1052L | 4376003, 4342161 | Nokia's two-axis compass converter reading a magnetoresistive sensor, a target of the CBUS beside the UEMEK (device 7) | 2 | — | [5140](dct4/5140-npl4/facts.yaml) `NPL-4`, [5140](dct4/5140-npl5/facts.yaml) `NPL-5` |
| an ambient thermometer: an NTC on a divider read on the power chip's A/D | `dct4` | NTC |  | a 1 % NTC at the foot of a divider, its two ends read on two of the UEMEK's A/D inputs (AuxDet and Headint2), the temperature the phone's software computes from the two readings | 2 | — | [5140](dct4/5140-npl4/facts.yaml) `NPL-4`, [5140](dct4/5140-npl5/facts.yaml) `NPL-5` |

### LED drivers

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| LED drivers (TK65600, TK11851, LM2795, LM3500, LM3353) | `dct4` `bb5` | TK65600, TK11851, TK11891, LM2795, LM3500, LM3353 |  | white-LED and backlight converters switched by a PMIC output or a pin | 145 | — | [1110](dct4/1110-rh69/facts.yaml) `RH-69`, [1110](dct4/1110-rh70/facts.yaml) `RH-70`, [1112](dct4/1112-rh92/facts.yaml) `RH-92`, [1112](dct4/1112-rh93/facts.yaml) `RH-93` and 141 more |
| LED controllers on I2C (LP5521, LP5522, LP5523, TCA6507) | `bb5` | LP5521, LP5522, LP5523, TCA6507 |  | a programmable LED driver with an I2C register set | 42 | — | [3600 slide](bb5/3600-slide-rm352/facts.yaml) `RM-352`, [3720 classic](bb5/3720-classic-rm518/facts.yaml) `RM-518`, [5230](bb5/5230-rm588/facts.yaml) `RM-588`, [5530 XpressMusic](bb5/5530-xpressmusic-rm504/facts.yaml) `RM-504` and 38 more |

### Wireless LAN

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| WLAN module | `dct4` |  |  | the 9500's wireless LAN, on the application side | 4 | arm; its program host-loaded; at the OMAP1510's EMIFS memory interface; needed for wireless LAN | [6620](dct4/6620-nhl12/facts.yaml) `NHL-12`, [9300i](dct4/9300i-ra8/facts.yaml) `RA-8`, [9500](dct4/9500-ra2/facts.yaml) `RA-2`, [9500b](dct4/9500b-ra3/facts.yaml) `RA-3` |
| TI WL1271 (WLAN, Bluetooth, FM) | `bb5` | WL1271 |  | a WLAN, Bluetooth and FM combo chip on SDIO/UART | 6 | its program host-loaded; at SDIO, and a UART for its Bluetooth side; needed for wireless LAN, Bluetooth and the FM radio | [C6-01](bb5/c6-01-rm718/facts.yaml) `RM-718`, [C7-00](bb5/c7-00-rm675/facts.yaml) `RM-675`, [E6-00](bb5/e6-00-rm609/facts.yaml) `RM-609`, [E7-00](bb5/e7-00-rm626/facts.yaml) `RM-626` and 2 more |
| TI WL1251 WLAN | `bb5` | WL1251 |  | a WLAN chip on SPI | 2 | its program host-loaded; at SPI; needed for wireless LAN | [E5-00](bb5/e5-00-rm632/facts.yaml) `RM-632`, [E5-00](bb5/e5-00-rm634/facts.yaml) `RM-634` |
| ST STLC4370 WLAN | `bb5` | STLC4370 |  | a WLAN chip on SPI (E60, E61, E70; the 6136 UMA) | 7 | its program host-loaded; at SPI; needed for wireless LAN | [6136](bb5/6136-rm199/facts.yaml) `RM-199`, [E60](bb5/e60-rm49/facts.yaml) `RM-49`, [E61](bb5/e61-rm89/facts.yaml) `RM-89`, [E61i](bb5/e61i-rm227/facts.yaml) `RM-227` and 3 more |
| ST STLC4550 / STLC4560 WLAN with RF5924 | `bb5` | STLC4550, STLC4560, RF5924 |  | a WLAN chip with its RF5924 front end, on SPI (N95, N82, E-series, the 6086 UMA) | 21 | its program host-loaded; at SPI; needed for wireless LAN | [6086](bb5/6086-rm188/facts.yaml) `RM-188`, [6086](bb5/6086-rm260/facts.yaml) `RM-260`, [E51](bb5/e51-rm244/facts.yaml) `RM-244`, [E61i](bb5/e61i-rm227/facts.yaml) `RM-227` and 17 more |
| Broadcom BCM4329 (WLAN and Bluetooth) | `bb5` | BCM4329 |  | a WLAN and Bluetooth chip on SPI or SDIO (C3-01 class, Symbian^3) | 3 | its program host-loaded; at SPI or SDIO, and a UART for its Bluetooth side; needed for wireless LAN and Bluetooth | [C3-00](bb5/c3-00-rm614/facts.yaml) `RM-614`, [C3-01](bb5/c3-01-rm640/facts.yaml) `RM-640`, [X3-02](bb5/x3-02-rm639/facts.yaml) `RM-639` |
| a WLAN module ('Size 4.0', Murata LBWA19) | `bb5` | LBWA19, Size 4.0 |  | a WLAN module taking its software from the host over SPI | 13 | its program host-loaded; at SPI; needed for wireless LAN | [5800 XpressMusic](bb5/5800-xpressmusic-rm356/facts.yaml) `RM-356`, [6300i](bb5/6300i-rm337/facts.yaml) `RM-337`, [6301](bb5/6301-rm322/facts.yaml) `RM-322`, [6301](bb5/6301-rm323/facts.yaml) `RM-323` and 9 more |

### NFC

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| NXP PN512 / PN5120 NFC modem | `bb5` | PN512, PN5120 |  | an NFC front end on I2C (6131 NFC, 6212 classic) | 2 | — | [6131 NFC](bb5/6131-nfc-rm216/facts.yaml) `RM-216`, [6212 classic](bb5/6212-classic-rm396/facts.yaml) `RM-396` |

### Broadcast receivers

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| a DVB-H receiver | `bb5` | DVB-H |  | a mobile-TV receiver on SPI (N92, N77, N96, 5330 Mobile TV Edition) | 5 | — | [5330 XpressMusic](bb5/5330-xpressmusic-rm615/facts.yaml) `RM-615`, [N77](bb5/n77-rm194/facts.yaml) `RM-194`, [N92](bb5/n92-rm100/facts.yaml) `RM-100`, [N96](bb5/n96-rm247/facts.yaml) `RM-247` and 1 more |

### Battery packs

| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried by |
|---|---|---|---|---|---:|---|---|
| BLD-3 | `dct4` |  |  | a battery pack | 5 | — | [3205](dct4/3205-rm11/facts.yaml) `RM-11`, [3300](dct4/3300-nem1/facts.yaml) `NEM-1`, [6610i](dct4/6610i-rm37/facts.yaml) `RM-37`, [7250](dct4/7250-nhl4j/facts.yaml) `NHL-4J` and 1 more |
| BL-5C | `dct4` `bb5` |  |  | a battery pack | 57 | — | [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1112](dct4/1112-rh92/facts.yaml) `RH-92`, [1600](dct4/1600-rh64/facts.yaml) `RH-64`, [1650](dct4/1650-rm305/facts.yaml) `RM-305` and 53 more |
| BL-4C | `dct4` `bb5` |  |  | a battery pack | 21 | — | [1202](dct4/1202-rh112/facts.yaml) `RH-112`, [2220 slide](dct4/2220-slide-rm591/facts.yaml) `RM-591`, [2690](bb5/2690-rm635/facts.yaml) `RM-635`, [3500 classic](bb5/3500-classic-rm272/facts.yaml) `RM-272` and 17 more |
| BLC-2 | `dct4` |  |  | a battery pack | 6 | — | [2220](dct4/2220-rh40/facts.yaml) `RH-40`, [2260](dct4/2260-rh41/facts.yaml) `RH-41`, [3360](dct4/3360-npw1pa/facts.yaml) `NPW-1PA`, [3586](dct4/3586-rh44/facts.yaml) `RH-44` and 2 more |
| BL-6C | `dct4` `bb5` |  |  | a battery pack | 9 | — | [3152](dct4/3152-rm61/facts.yaml) `RM-61`, [3155](dct4/3155-rm41/facts.yaml) `RM-41`, [6012](dct4/6012-rm20/facts.yaml) `RM-20`, [6235](dct4/6235-rm60/facts.yaml) `RM-60` and 5 more |
| BL-5B | `dct4` `bb5` |  |  | a battery pack | 19 | — | [3220](dct4/3220-rh37/facts.yaml) `RH-37`, [3220b](dct4/3220b-rh49/facts.yaml) `RH-49`, [3230](dct4/3230-rm51/facts.yaml) `RM-51`, [5140](dct4/5140-npl5/facts.yaml) `NPL-5` and 15 more |
| BL-4B | `dct4` `bb5` |  |  | a battery pack | 7 | — | [2660](dct4/2660-rm292/facts.yaml) `RM-292`, [6111](dct4/6111-rm82/facts.yaml) `RM-82`, [7370](bb5/7370-rm70/facts.yaml) `RM-70`, [7373](bb5/7373-rm209/facts.yaml) `RM-209` and 3 more |
| BLB-2 | `dct4` |  |  | a battery pack | 3 | — | [6340](dct4/6340-npm2nx/facts.yaml) `NPM-2NX`, [7650](dct4/7650-nhl2na/facts.yaml) `NHL-2NA`, [8310](dct4/8310-nhm7/facts.yaml) `NHM-7` |
| BMC-3 | `dct4` |  |  | a battery pack | 3 | — | [2220](dct4/2220-rh40/facts.yaml) `RH-40`, [2260](dct4/2260-rh41/facts.yaml) `RH-41`, [3360](dct4/3360-npw1pa/facts.yaml) `NPW-1PA` |
| BP-5L | `dct4` `bb5` |  |  | a battery pack | 5 | — | [7710](dct4/7710-rm12/facts.yaml) `RM-12`, [9500](dct4/9500-ra2/facts.yaml) `RA-2`, [9500b](dct4/9500b-ra3/facts.yaml) `RA-3`, [E62](bb5/e62-rm88/facts.yaml) `RM-88` and 1 more |
| BP-6M | `dct4` `bb5` |  |  | a battery pack | 11 | — | [3250](bb5/3250-rm38/facts.yaml) `RM-38`, [6233](bb5/6233-rm145/facts.yaml) `RM-145`, [6234](bb5/6234-rm123/facts.yaml) `RM-123`, [6280](bb5/6280-rm78/facts.yaml) `RM-78` and 7 more |
| BL-5CA | `dct4` `bb5` |  |  | a battery pack | 4 | — | [1112](dct4/1112-rh92/facts.yaml) `RH-92`, [1650](dct4/1650-rm305/facts.yaml) `RM-305`, [2323 classic](dct4/2323-classic-rm543/facts.yaml) `RM-543`, [2700 classic](bb5/2700-classic-rm561/facts.yaml) `RM-561` |
| BL-5X | `dct4` |  |  | a battery pack | 2 | — | [8800](dct4/8800-rm13/facts.yaml) `RM-13`, [8801](dct4/8801-rm33/facts.yaml) `RM-33` |
| BL-4S | `dct4` `bb5` |  |  | a battery pack | 7 | — | [3600 slide](bb5/3600-slide-rm352/facts.yaml) `RM-352`, [3710 fold](bb5/3710-fold-rm509/facts.yaml) `RM-509`, [3710 fold](bb5/3710-fold-rm510/facts.yaml) `RM-510`, [7020](bb5/7020-rm497/facts.yaml) `RM-497` and 3 more |
| BL-4CT | `dct4` `bb5` |  |  | a battery pack | 13 | — | [2720 fold](dct4/2720-fold-rm520/facts.yaml) `RM-520`, [5310 XpressMusic](bb5/5310-xpressmusic-rm303/facts.yaml) `RM-303`, [5310 XpressMusic](bb5/5310-xpressmusic-rm304/facts.yaml) `RM-304`, [5630 XpressMusic](bb5/5630-xpressmusic-rm431/facts.yaml) `RM-431` and 9 more |
| BLB-3 | `dct4` |  |  | a battery pack | 1 | — | [6340](dct4/6340-npm2nx/facts.yaml) `NPM-2NX` |
| BL-8N | `dct4` |  |  | a battery pack | 2 | — | [7280](dct4/7280-rm14/facts.yaml) `RM-14`, [7380](dct4/7380-rm111/facts.yaml) `RM-111` |
| BP-6X | `dct4` |  |  | a battery pack | 1 | — | [8800 Sirocco](dct4/8800-sirocco-rm165/facts.yaml) `RM-165` |

<!-- @generated end overview-hardware -->

**Not in the inventory**: system connectors and cables (FBUS, MBUS, Pop-Port and their accessories), vibra motors,
microphones and speakers, SIM filters, antennas, crystals. They are in the products' cells.

## 3. What the firmware says of the hardware

A software image is a second witness beside the documents. It names no part number, but it says what the software
expects to find: which main ASICs its container accepts, where the register blocks are, how much RAM it maps, which
flash parts its driver knows, which drivers it was built with. The census reads these for every build (`census:dct4`,
`census:bb5`, `census:dct3`); each product's files carry its own, and these are the totals.

<!-- @generated begin overview-firmware: `cargo xtask catalog gen` -->

### Builds and DSP programs

| Family | Distinct builds | Decryption | DSP programs, distinct by `CodeId` |
|---|---:|---|---|
| MAD | 127 | plain 127 | `dsp` 118 |
| UPP | 608 | partial 9, refused 29, supported 570 | `dsp` 578 |
| WD2 | 141 | partial 141 | `dsp` 34 |
| TIKU | 73 | supported 73 | `adsp` 73, `cdsp` 73 |
| RAP | 736 | plain 736 | `dsp` 378 |
| Juno | 16 | plain 16 |  |
| **all** | 1703 | | 1254 |

### Accepted ASIC ids

| ASIC id | Product types | Families | Main ASICs and application processors the documents name for those product types |
|---|---:|---|---|
| `0003192101001003` | 1 | rap | OMAP2420 1, RAPIDO YAWE v1.1x 1 |
| `0003192101001103` | 1 | rap | OMAP2420 1, RAPIDO YAWE v1.1x 1 |
| `0003192101001203` | 1 | rap | OMAP2420 1, RAPIDO YAWE v1.1x 1 |
| `0003192101002000` | 14 | rap | HELEN3 (OMAP1710) 14, RAP3G v2.x 10, RAP3GS v2.0 4 |
| `0003192101002003` | 44 | rap | RAPIDO YAWE v1.1x 36, RAPIDO v1.1x 8, OMAP2420 1 |
| `0003192101002100` | 14 | rap | HELEN3 (OMAP1710) 14, RAP3G v2.x 10, RAP3GS v2.0 4 |
| `0003192101002200` | 15 | rap | HELEN3 (OMAP1710) 15, RAP3G v2.x 11, RAP3GS v2.0 4 |
| `0003192101011103` | 9 | rap | RAPIDO YAWE v1.1x 8, RAPIDO v1.1x 1 |
| `0003192101012200` | 6 | rap | HELEN3 (OMAP1710) 4, RAP3G v2.x 3, OMAP2420 2, RAP3GS v2.0 2, RAPS v3.0x 1 |
| `0003192101021105` | 1 | rap | RAPIDO v1.1x 1 |
| `0003192102001104` | 1 | rap | RAPUYAMA v1.1x 1 |
| `0003192102011104` | 2 | rap | RAPUYAMA v1.1x 2 |
| `0003192103002107` | 2 | rap | a RAP die no document names 2 |
| `0003192103022107` | 2 | rap | a RAP die no document names 2 |
| `000C192101001003` | 1 | rap | OMAP2420 1, RAPIDO YAWE v1.1x 1 |
| `000C192101001103` | 1 | rap | OMAP2420 1, RAPIDO YAWE v1.1x 1 |
| `000C192101001203` | 1 | rap | OMAP2420 1, RAPIDO YAWE v1.1x 1 |
| `000C192101002000` | 14 | rap | HELEN3 (OMAP1710) 14, RAP3G v2.x 10, RAP3GS v2.0 4 |
| `000C192101002003` | 44 | rap | RAPIDO YAWE v1.1x 36, RAPIDO v1.1x 8, OMAP2420 1 |
| `000C192101002100` | 14 | rap | HELEN3 (OMAP1710) 14, RAP3G v2.x 10, RAP3GS v2.0 4 |
| `000C192101002200` | 15 | rap | HELEN3 (OMAP1710) 15, RAP3G v2.x 11, RAP3GS v2.0 4 |
| `000C192101011103` | 9 | rap | RAPIDO YAWE v1.1x 8, RAPIDO v1.1x 1 |
| `000C192101012200` | 6 | rap | HELEN3 (OMAP1710) 4, RAP3G v2.x 3, OMAP2420 2, RAP3GS v2.0 2, RAPS v3.0x 1 |
| `000C192101021105` | 1 | rap | RAPIDO v1.1x 1 |
| `000C192102001104` | 1 | rap | RAPUYAMA v1.1x 1 |
| `000C192103002107` | 2 | rap | a RAP die no document names 2 |
| `000C192103022107` | 2 | rap | a RAP die no document names 2 |
| `000C192103032108` | 2 | rap | a RAP die no document names 2 |
| `0010` | 11 | upp | UPP v2.3 / v2.4 (UPP4M v2) 8, UPP8M v1.x 1, UPP8M v2.x 1 |
| `0011` | 9 | upp | UPP v2.3 / v2.4 (UPP4M v2) 8 |
| `0082` | 14 | wd2 | UPP_WD2 v3.2 10, UPP_WD2 v2.x 5 |
| `0101051103000000` | 1 | rap | RAPIDO YAWE v1.1x 1 |
| `0103192101001101` | 32 | rap | RAPGSM v1.1 32 |
| `0103192101003000` | 53 | rap | RAP3GS v2.0 28, RAPS v3.0x 17, HELEN3 (OMAP1710) 9, RAP3G v3.0 5, RAP3GS v3.02 3, OMAP2420 2, RAP3G v2.x 2 |
| `0103192101013000` | 4 | rap | OMAP2420 2, RAP3GS v2.0 2, HELEN3 (OMAP1710) 1, RAP3G v2.x 1, RAPS v3.0x 1 |
| `010C192101001101` | 32 | rap | RAPGSM v1.1 32 |
| `010C192101003000` | 38 | rap | RAP3GS v2.0 28, HELEN3 (OMAP1710) 9, RAP3G v3.0 5, RAP3GS v3.02 3, OMAP2420 2, RAP3G v2.x 2, RAPS v3.0x 2 |
| `010C192101013000` | 20 | rap | RAPS v3.0x 16, RAP3GS v2.0 3, HELEN3 (OMAP1710) 2, OMAP2420 2, RAP3G v2.x 1 |
| `0120` | 71 | unknown, upp | UPP8M v2.x 28, UPP8M v3.x 15, UPP8M v1.x 14, UPP2M v2.x 11, UPP2M v1.0 5, UPP8M v4.x 4, a UPP die no document read names 1 |
| `0121` | 34 | upp | UPP8M v2.x 12, UPP2M v2.x 11, UPP8M v1.x 8, UPP2M v1.0 5, UPP8M v3.x 3, UPP8M v4.x 1, a UPP die no document read names 1 |
| `0203192102004100` | 7 | rap | RAPS2 / RAP3GS2 v4 7 |
| `0203192102024100` | 7 | rap | RAPS2 / RAP3GS2 v4 7 |
| `0203192102034000` | 2 | rap | RAPS2 / RAP3GS2 v4 2 |
| `0203192102034100` | 2 | rap | RAPS2 / RAP3GS2 v4 2 |
| `0203192102044100` | 7 | rap | RAPS2 / RAP3GS2 v4 7 |
| `0203192102054100` | 2 | rap | RAPS2 / RAP3GS2 v4 2 |
| `020C192102004100` | 7 | rap | RAPS2 / RAP3GS2 v4 7 |
| `020C192102024100` | 7 | rap | RAPS2 / RAP3GS2 v4 7 |
| `020C192102034000` | 2 | rap | RAPS2 / RAP3GS2 v4 2 |
| `020C192102034100` | 2 | rap | RAPS2 / RAP3GS2 v4 2 |
| `020C192102044100` | 7 | rap | RAPS2 / RAP3GS2 v4 7 |
| `020C192102054100` | 2 | rap | RAPS2 / RAP3GS2 v4 2 |
| `0303192101023000` | 1 | rap | RAP3GS v2.0 1 |
| `0303192101033000` | 1 | rap | RAPS v3.0x 1 |
| `030C192101023000` | 15 | rap | RAP3GS v2.0 10, RAP3GS v3.02 3, RAPS v3.0x 2 |
| `030C192101033000` | 15 | rap | RAPS v3.0x 15 |
| `0400000200000000` | 2 | rap | RAPUYAMA v1.1x 2 |
| `1010` | 9 | upp | UPP v2.3 / v2.4 (UPP4M v2) 8 |
| `1015` | 9 | upp | UPP v2.3 / v2.4 (UPP4M v2) 8 |
| `1021` | 19 | upp | UPP2M v2.x 11, UPP2M v1.0 5, UPP v2.3 / v2.4 (UPP4M v2) 4, UPP8M v2.x 3 |
| `1051` | 7 | tiku | TIKUEDGE v1.x 5 |
| `1052` | 16 | tiku | TIKUEDGE v1.x 11, TIKUEDGE v2.0 3 |
| `1080` | 4 | wd2 | UPP_WD2 v2.x 3, UPP_WD2 v3.2 2 |
| `1081` | 13 | wd2 | UPP_WD2 v3.2 10, UPP_WD2 v2.x 4 |
| `10C6` | 3 | tiku | TIKU v1.2x (WCDMA) 2 |
| `10CE` | 3 | tiku | TIKU v1.2x (WCDMA) 2 |
| `1120` | 69 | unknown, upp | UPP8M v2.x 28, UPP8M v3.x 15, UPP8M v1.x 12, UPP2M v2.x 11, UPP2M v1.0 5, UPP8M v4.x 4, a UPP die no document read names 1 |
| `1124` | 3 | upp | UPP8M v2.x 3 |
| `1126` | 3 | upp | UPP8M v2.x 3 |
| `1130` | 52 | upp | UPP8M v3.x 19, UPP8M v4.x 17, UPP8M v2.x 8, OMAP1510 (HELEN) 6, UPP2M v2.x 6, UPP4M v3 4, StUF (stacked UPP + flash) 3, UPP8M v6.x 2 |
| `1131` | 49 | upp | UPP8M v3.x 19, UPP8M v4.x 17, OMAP1510 (HELEN) 6, UPP2M v2.x 6, UPP8M v2.x 5, UPP4M v3 4, StUF (stacked UPP + flash) 3, UPP8M v6.x 2 |
| `1201` | 21 | upp | UPP2M v2.x 11, UPP v2.3 / v2.4 (UPP4M v2) 5, UPP2M v1.0 5, UPP8M v2.x 3 |
| `2030` | 6 | upp | UPP2M v2.x 6 |
| `2031` | 11 | upp | UPP2M v2.x 6, UPP4M v3 4 |
| `2032` | 6 | upp | UPP2M v2.x 6 |
| `2033` | 6 | upp | UPP2M v2.x 6 |
| `2051` | 7 | tiku | TIKUEDGE v1.x 5, TIKUEDGE v2.0 3 |
| `2140` | 46 | upp | UPP8M v4.x 17, UPP8M v3.x 10, UPP8M v2.x 9, UPP2M v2.x 6, OMAP1510 (HELEN) 5, UPP4M v3 4, StUF (stacked UPP + flash) 3, UPP8M v6.x 2, UPP8M v1.x 1, a UPP die no document read names 1 |
| `2141` | 32 | upp | UPP8M v4.x 13, UPP8M v2.x 6, UPP8M v3.x 6, OMAP1510 (HELEN) 5, UPP4M v3 4, StUF (stacked UPP + flash) 3, UPP8M v6.x 2, UPP8M v1.x 1, a UPP die no document read names 1 |
| `2142` | 50 | upp | UPP8M v4.x 18, UPP8M v3.x 11, UPP8M v2.x 10, UPP2M v2.x 6, OMAP1510 (HELEN) 5, UPP4M v3 4, StUF (stacked UPP + flash) 3, UPP8M v6.x 2, UPP8M v1.x 1, a UPP die no document read names 1 |
| `2143` | 19 | upp | UPP8M v4.x 10, UPP4M v3 4, UPP8M v3.x 3, UPP8M v6.x 2 |
| `2200050920030000` | 5 | juno | Juno (Broadcom BCM21351) 5 |
| `22000509200C0000` | 5 | juno | Juno (Broadcom BCM21351) 5 |
| `2201` | 21 | upp | UPP2M v2.x 11, UPP v2.3 / v2.4 (UPP4M v2) 5, UPP2M v1.0 5, UPP8M v2.x 3 |
| `2292` | 6 | upp | UPPCosto v1.3 6 |
| `2293` | 4 | upp | none named |
| `3040` | 5 | upp | UPP4M v3 5, UPP4M v4.3 3 |
| `3160` | 36 | upp | UPP8M v6.x 24, UPP8M v4.x 10, UPP8M v3.x 2 |
| `3161` | 36 | upp | UPP8M v6.x 24, UPP8M v4.x 10, UPP8M v3.x 2 |
| `3162` | 23 | upp | UPP8M v6.x 22 |
| `3164` | 23 | upp | UPP8M v6.x 22 |
| `3166` | 23 | upp | UPP8M v6.x 22 |
| `3168` | 10 | upp | UPP8M v6.x 9 |
| `4003192101001203` | 1 | rap | OMAP2420 1, RAPIDO YAWE v1.1x 1 |
| `4003192101002003` | 51 | rap | RAPIDO YAWE v1.1x 43, RAPIDO v1.1x 8, OMAP2420 6, Nomadik STn8815 2 |
| `4003192101011103` | 51 | rap | RAPIDO YAWE v1.1x 43, RAPIDO v1.1x 8, OMAP2420 6, Nomadik STn8815 2 |
| `4003192101011105` | 14 | rap | RAPIDO v1.1x 7, RAPIDO YAWE v1.1x 6, OMAP2420 1, a RAP die no document names 1 |
| `4003192101021103` | 50 | rap | RAPIDO YAWE v1.1x 42, RAPIDO v1.1x 8, OMAP2420 6, Nomadik STn8815 1 |
| `4003192101021105` | 13 | rap | RAPIDO YAWE v1.1x 6, RAPIDO v1.1x 6, OMAP2420 1, a RAP die no document names 1 |
| `4003192101031103` | 48 | rap | RAPIDO YAWE v1.1x 43, OMAP2420 6, RAPIDO v1.1x 5, Nomadik STn8815 2 |
| `4003192101031105` | 10 | rap | RAPIDO YAWE v1.1x 5, RAPIDO v1.1x 5, OMAP2420 1 |
| `4003192101051103` | 25 | rap | RAPIDO YAWE v1.1x 24, Nomadik STn8815 1, RAPIDO v1.1x 1 |
| `4003192101051105` | 2 | rap | RAPIDO v1.1x 1, a RAP die no document names 1 |
| `4003192102001104` | 16 | rap | RAPUYAMA v1.1x 16 |
| `4003192103022107` | 2 | rap | a RAP die no document names 2 |
| `4003192103032108` | 2 | rap | a RAP die no document names 2 |
| `400C192101001203` | 1 | rap | OMAP2420 1, RAPIDO YAWE v1.1x 1 |
| `400C192101002003` | 51 | rap | RAPIDO YAWE v1.1x 43, RAPIDO v1.1x 8, OMAP2420 6, Nomadik STn8815 2 |
| `400C192101011103` | 51 | rap | RAPIDO YAWE v1.1x 43, RAPIDO v1.1x 8, OMAP2420 6, Nomadik STn8815 2 |
| `400C192101011105` | 14 | rap | RAPIDO v1.1x 7, RAPIDO YAWE v1.1x 6, OMAP2420 1, a RAP die no document names 1 |
| `400C192101021103` | 50 | rap | RAPIDO YAWE v1.1x 42, RAPIDO v1.1x 8, OMAP2420 6, Nomadik STn8815 1 |
| `400C192101021105` | 13 | rap | RAPIDO YAWE v1.1x 6, RAPIDO v1.1x 6, OMAP2420 1, a RAP die no document names 1 |
| `400C192101031103` | 48 | rap | RAPIDO YAWE v1.1x 43, OMAP2420 6, RAPIDO v1.1x 5, Nomadik STn8815 2 |
| `400C192101031105` | 13 | rap | RAPIDO YAWE v1.1x 6, RAPIDO v1.1x 6, OMAP2420 1, a RAP die no document names 1 |
| `400C192101051103` | 25 | rap | RAPIDO YAWE v1.1x 24, Nomadik STn8815 1, RAPIDO v1.1x 1 |
| `400C192101051105` | 2 | rap | RAPIDO v1.1x 1, a RAP die no document names 1 |
| `400C192102001104` | 16 | rap | RAPUYAMA v1.1x 16 |
| `400C192103022107` | 2 | rap | a RAP die no document names 2 |
| `400C192103032108` | 2 | rap | a RAP die no document names 2 |
| `6003192102001104` | 16 | rap | RAPUYAMA v1.1x 16 |
| `6003192102011104` | 18 | rap | RAPUYAMA v1.1x 18 |
| `6003192102021104` | 20 | rap | RAPUYAMA v1.1x 20 |
| `6003192102031104` | 11 | rap | RAPUYAMA v1.1x 11 |
| `600C192102001104` | 16 | rap | RAPUYAMA v1.1x 16 |
| `600C192102011104` | 20 | rap | RAPUYAMA v1.1x 20 |
| `600C192102021104` | 20 | rap | RAPUYAMA v1.1x 20 |
| `600C192102031104` | 19 | rap | RAPUYAMA v1.1x 19 |

### Flash parts the builds' drivers know

| JEDEC manufacturer id | Device ids | Product types | Families |
|---|---:|---:|---|
| `0001` | 16 | 74 | tiku, upp, wd2 |
| `0004` | 6 | 42 | tiku, upp |
| `001F` | 7 | 4 | tiku |
| `0020` | 14 | 143 | tiku, upp, wd2 |
| `002C` | 4 | 2 | tiku |
| `0062` | 5 | 2 | tiku |
| `0089` | 29 | 134 | tiku, upp, wd2 |
| `0098` | 16 | 2 | tiku |
| `00EC` | 10 | 133 | tiku, upp, wd2 |

<!-- @generated end overview-firmware -->

What to take from them:

- **An accepted ASIC id is not a die.** A container lists every id its build was released for, and the lists are
  family-wide: one list serves UPP8M v1 and v2, another grows over a product's life as dies are added. The table's last
  column shows it: most ids go with several documented dies. A few ids are exclusive: `2292` (the UPPCosto phones),
  `2293` (the 1202, 1661, 1662 and 5030, whose die no document names), `3040`, and the TIKU and WD2 ids. So the catalog
  takes the die from the documents and uses the ids only to corroborate.
- **The UPP's register blocks sit at one set of addresses**: its builds carry one of two tables of hardware block
  addresses, a single row apart.
- **A DSP program is per build** on the UPP and on TIKU, and shared across builds on WD2.
- **The flash table is what the driver knows, not what the board carries.** It lists every part the software line
  supports; the builds of about half the UPP product types list the Samsung dies `00EC:22F0` and `00EC:22F8`. The
  fitted part is in the documents.
- **A driver in a build places no part.** The builds of the 8310 and of the first CDMA and TDMA phones name the
  Bluetooth driver `ollie`, and their documents list no Bluetooth; the 3300's builds name `lprf`, whose UART the
  documents give to the music DSP's link. A driver name corroborates a part a document names; alone it is listed as
  evidence (the kind "other drivers the builds name" in section 2).
- **Display drivers name the panels a product may be fitted with**: a build carries the driver of every such panel and
  picks one at start-up.
- **The builds of the first UPP8M phones and of the CDMA phones set up a memory-management unit** through coprocessor
  15, in every build, where the record says ARM7TDMI. Whether that code runs, and on what core, the census cannot say.
  It is the largest open question the images raised: beside the CDMA phones it touches the 8310, 3510, 3590 and 8390,
  and the earliest builds of the 5100 and the 3510i carry such a set-up too, their later builds none.

And of BB5 and DCT-3:

- **Nothing read is enciphered.** Every BB5 core and every DCT-3 MCU image the census read is plain.
- **A BB5 ASIC-id entry names a release line, not a die.** One entry serves RAP3G and RAP3GS, another RAPIDO and RAPIDO
  YAWE, a third five dies. As on DCT-4, the catalog takes the die from the documents.
- **The core class is read from the code** where no document names a core: an ARM926 class and an ARM11 class, by what
  the cellular software does with the system-control coprocessor. The two rows of the cores' table in section 2 are that
  reading; three product types' software shows neither.
- **A BB5 DSP program is a partition, one a build**, and the builds of one software line share programs: the RAP
  family's distinct programs are about half its builds. The RAPUYAMA phones carry a second, small DSP partition whose
  content is not read.
- **Every DCT-3 MCU image carries one run of DSP code**, nearly one distinct run a build. It is the part the MCU
  uploads; the mask ROM it complements is in no package.
- **A BB5 image names its devices**: the cellular engine's NOR, the application engine's NAND, MuxOneNAND, MMC. The
  token of the application engine's flash algorithm names an OMAP1610, OMAP1710, OMAP2420 or STn8815 arrangement; the
  documents say HELEN3 (OMAP1710) for every phone whose algorithm says OMAP1610, and both statements are in those
  products' cells.

## 4. The combinations

Generation by generation: the main ASIC against the PMIC, the recipes (a main ASIC, a PMIC and an RF IC), the rare
combinations and the alternatives inside one product type.

<!-- @generated begin overview-recipes: `cargo xtask catalog gen` -->

### Main ASIC by PMIC: `dct3/`

Product types that carry both, by the documents and the images; a type with alternatives counts in each cell.

| Main ASIC | CCONT | no PMIC read | all |
|---|---:|---:|---:|
| MAD2 (rom3, rom4) | 11 | · | 11 |
| MAD2PR1 | 2 | · | 2 |
| MAD2WD1 | 17 | · | 17 |
| MAD1 | 2 | · | 2 |
| MAD4 | 6 | · | 6 |

### Platform recipes: `dct3/`

19 distinct combinations of main ASIC, PMIC, RF IC, memory arrangement and display over 40 product types; 10 of them are carried by one product type alone. Those carried by three or more:

| Product types | Main ASIC | PMIC | RF | Memory | Display | UI | Carried by |
|---:|---|---|---|---|---|---|---|
| 7 | MAD2 (rom3, rom4) | CCONT | CRFU and SUMMA / PLUSSA | a serial EEPROM / 8 Mbit NOR / SRAM | monochrome 84 x 48 |  | [5110](dct3/5110-nse1/facts.yaml) `NSE-1`, [5110i](dct3/5110i-nse2/facts.yaml) `NSE-2`, [5130](dct3/5130-nsk1/facts.yaml) `NSK-1`, [5190](dct3/5190-nsb1/facts.yaml) `NSB-1` and 3 more |
| 7 | MAD2WD1 | CCONT | HAGAR 5 | 16 Mbit NOR / SRAM | monochrome 84 x 48 |  | [3310](dct3/3310-nhm5/facts.yaml) `NHM-5`, [3390](dct3/3390-npb1/facts.yaml) `NPB-1`, [8210](dct3/8210-nsm3/facts.yaml) `NSM-3`, [8250](dct3/8250-nsm3d/facts.yaml) `NSM-3D` and 3 more |
| 3 | MAD2WD1 | CCONT | HAGAR 5 | 32 Mbit NOR / SRAM | monochrome 84 x 48 |  | [3330](dct3/3330-nhm6/facts.yaml) `NHM-6`, [5210](dct3/5210-nsm5/facts.yaml) `NSM-5`, [8855](dct3/8855-nsm4/facts.yaml) `NSM-4` |
| 3 | MAD4 | CCONT | [U] | 16 Mbit NOR / a serial EEPROM / SRAM | monochrome 84 x 48 |  | [5170i](dct3/5170i-nsd1fw/facts.yaml) `NSD-1FW`, [5180i](dct3/5180i-nsd1gw/facts.yaml) `NSD-1GW`, [5185](dct3/5185-nsd1aw/facts.yaml) `NSD-1AW` |

### Rare combinations: `dct3/`

With builds read, and alone in their combination:

| Product types | Main ASIC | PMIC | RF | Memory | Display | UI | Carried by |
|---:|---|---|---|---|---|---|---|
| 1 | MAD2 (rom3, rom4) | CCONT | CRFU and SUMMA / PLUSSA | 16 Mbit NOR / a serial EEPROM / SRAM | [U] |  | [8810](dct3/8810-nse6/facts.yaml) `NSE-6` |
| 1 | MAD2 (rom3, rom4) | CCONT | CRFU and SUMMA / PLUSSA | a serial EEPROM / 8 Mbit NOR / SRAM | monochrome 84 x 48 / monochrome 640 x 200 |  | [9110](dct3/9110-rae2/facts.yaml) `RAE-2` |
| 1 | MAD2PR1 | CCONT | CRFU and SUMMA / PLUSSA | 16 Mbit NOR / 32 Mbit NOR / a serial EEPROM / SRAM | [U] |  | [7110](dct3/7110-nse5/facts.yaml) `NSE-5` |
| 1 | MAD2PR1 | CCONT | CRFU and SUMMA / PLUSSA | 16 Mbit NOR / a serial EEPROM / SRAM | monochrome 84 x 48 |  | [3210](dct3/3210-nse8/facts.yaml) `NSE-8` |
| 1 | MAD2WD1 | CCONT | CRFU and SUMMA / PLUSSA | 16 Mbit NOR / a serial EEPROM / SRAM | [U] |  | [Card Phone 2.0](dct3/card-phone-2-0-rpm1/facts.yaml) `RPM-1` |
| 1 | MAD2WD1 | CCONT | HAGAR 5 | 16 Mbit NOR / 32 Mbit NOR / SRAM | monochrome 84 x 48 |  | [5510](dct3/5510-npm5/facts.yaml) `NPM-5` |
| 1 | MAD2WD1 | CCONT | HAGAR 5 | 16 Mbit NOR / SRAM | [U] |  | [2100](dct3/2100-nam2/facts.yaml) `NAM-2` |

### Main ASIC by PMIC: `dct4/`

Product types that carry both, by the documents and the images; a type with alternatives counts in each cell.

| Main ASIC | UEMK_EDGE | UEMK | UEM (v4.x, v6.0) | UEMC | UEMCR | UEMCLite (LITTI, Liteplus) | UEMEK | UEME | AEM | no PMIC read | all |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| UPP8M v2.x | 1 | 36 | 11 | 4 | · | · | · | 1 | · | · | 40 |
| UPP8M v3.x | 13 | 8 | · | 3 | · | · | 5 | · | · | · | 25 |
| UPP8M v1.x | · | 4 | 14 | · | · | · | · | 1 | · | · | 14 |
| UPP8M v4.x | 4 | 3 | · | 7 | 1 | · | 14 | · | · | · | 26 |
| UPP8M v6.x | · | · | · | · | · | 30 | 2 | · | · | · | 32 |
| UPP v2.3 / v2.4 (UPP4M v2) | · | 3 | 5 | · | · | · | · | · | · | · | 8 |
| UPP4M v3 | · | · | · | 1 | · | 9 | · | · | · | · | 10 |
| UPP4M v4.3 | · | · | · | · | · | 3 | · | · | · | · | 3 |
| UPP2M v1.0 | · | 5 | · | · | · | · | · | · | · | · | 5 |
| UPP2M v2.x | · | 5 | · | · | · | 7 | · | · | · | · | 12 |
| UPPCosto v1.3 | · | · | · | · | · | 8 | · | · | · | · | 8 |
| the die behind ASIC id 2293 | · | · | · | · | · | · | · | · | · | 4 | 4 |
| a UPP die no document read names | · | · | · | 1 | · | · | · | · | · | 10 | 11 |
| UPP_WD2 v2.x | · | 4 | 1 | · | · | · | · | · | 1 | · | 5 |
| UPP_WD2 v3.2 | · | 4 | · | · | · | · | 6 | 3 | · | · | 10 |
| TIKUEDGE v1.x | · | · | · | · | · | · | 13 | 2 | · | 4 | 19 |
| TIKUEDGE v2.0 | · | · | · | · | · | · | 6 | · | · | 1 | 7 |
| TIKU v1.2x (WCDMA) | · | 1 | · | · | · | · | · | 1 | 1 | 1 | 3 |
| OMAP1510 (HELEN) | 4 | · | · | 2 | · | · | 3 | · | · | · | 7 |
| StUF (stacked UPP + flash) | · | · | · | · | · | · | 3 | · | · | · | 3 |

### Platform recipes: `dct4/`

132 distinct combinations of main ASIC, PMIC, RF IC, memory arrangement and display over 223 product types; 82 of them are carried by one product type alone. Those carried by three or more:

| Product types | Main ASIC | PMIC | RF | Memory | Display | UI | Carried by |
|---:|---|---|---|---|---|---|---|
| 13 | UPP8M v6.x | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) | 256 Mbit NOR + 32 Mbit PSRAM combo | colour 128 x 160 (132 x 162 glass) | S40 5th, S40 5th/6th | [1680 classic](dct4/1680-classic-rm394/facts.yaml) `RM-394`, [1680 classic](dct4/1680-classic-rm395/facts.yaml) `RM-395`, [1680 classic](dct4/1680-classic-rm490/facts.yaml) `RM-490`, [1681 classic](dct4/1681-classic-rh118/facts.yaml) `RH-118` and 9 more |
| 7 | UPP8M v2.x | UEMK | the CDMA RF sets | 64 Mbit NOR | monochrome 96 x 65 | S30 | [2270](dct4/2270-rh3p/facts.yaml) `RH-3P`, [2275](dct4/2275-rh3dng/facts.yaml) `RH-3DNG`, [2280](dct4/2280-rh17/facts.yaml) `RH-17`, [2285](dct4/2285-rh3/facts.yaml) `RH-3` and 3 more |
| 7 | UPP8M v6.x | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) | 256 Mbit NOR + 32 Mbit PSRAM combo | colour 128 x 160 (132 x 162 glass) / a second display | S40 5th/6th | [2660](dct4/2660-rm292/facts.yaml) `RM-292`, [2660](dct4/2660-rm293/facts.yaml) `RM-293`, [2720 fold](dct4/2720-fold-rm519/facts.yaml) `RM-519`, [2720 fold](dct4/2720-fold-rm520/facts.yaml) `RM-520` and 3 more |
| 5 | UPP2M v1.0 / UPP2M v2.x | UEMK | Mjoelner (PMB3346, PMB3347) | 16 Mbit NOR | monochrome 96 x 65 | S30 | [1100](dct4/1100-rh18/facts.yaml) `RH-18`, [1100](dct4/1100-rh36/facts.yaml) `RH-36`, [1100](dct4/1100-rh38/facts.yaml) `RH-38`, [2300](dct4/2300-rm4/facts.yaml) `RM-4` and 1 more |
| 5 | a UPP die no document read names | [U] | [U] | [U] | [U] | S40 1st, S40 2nd | [5100](dct4/5100-npm6u/facts.yaml) `NPM-6U`, [6021](dct4/6021-rm95/facts.yaml) `RM-95`, [6030](dct4/6030-rm75/facts.yaml) `RM-75`, [6500](dct4/6500-nhl6u/facts.yaml) `NHL-6U` and 1 more |
| 4 | UPP2M v2.x | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) | 32 Mbit NOR | monochrome 96 x 68 | S30 | [1110](dct4/1110-rh69/facts.yaml) `RH-69`, [1110](dct4/1110-rh70/facts.yaml) `RH-70`, [1112](dct4/1112-rh92/facts.yaml) `RH-92`, [1112](dct4/1112-rh93/facts.yaml) `RH-93` |
| 4 | UPPCosto v1.3 | UEMCLite (LITTI, Liteplus) | UPPCosto's own radio (DRP2) | 32 Mbit NOR | monochrome 96 x 68 | S30 | [1112](dct4/1112-rh94/facts.yaml) `RH-94`, [1112](dct4/1112-rh95/facts.yaml) `RH-95`, [1200](dct4/1200-rh99/facts.yaml) `RH-99`, [1200b](dct4/1200b-rh100/facts.yaml) `RH-100` |
| 3 | TIKUEDGE v1.x | [U] | [U] | [U] | [U] | S40 2nd | [6170](dct4/6170-rm85/facts.yaml) `RM-85`, [7270](dct4/7270-rm9/facts.yaml) `RM-9`, [7280](dct4/7280-rm34/facts.yaml) `RM-34` |
| 3 | UPP v2.3 / v2.4 (UPP4M v2) | UEM (v4.x, v6.0) | the TDMA RF sets | 32 Mbit NOR | monochrome 84 x 48 | S30 | [3320](dct4/3320-npc1/facts.yaml) `NPC-1`, [3360](dct4/3360-npw1/facts.yaml) `NPW-1`, [3360](dct4/3360-npw1pa/facts.yaml) `NPW-1PA` |
| 3 | UPP v2.3 / v2.4 (UPP4M v2) | UEMK | the TDMA RF sets | 16 Mbit NOR | monochrome 84 x 48 | S30 | [1220](dct4/1220-nkc1/facts.yaml) `NKC-1`, [2220](dct4/2220-rh42/facts.yaml) `RH-42`, [2260](dct4/2260-rh41/facts.yaml) `RH-41` |
| 3 | UPP4M v3 | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) | 128 Mbit NOR + 16 Mbit PSRAM combo | colour 128 x 160 (132 x 162 glass) | S40 2nd | [6060](dct4/6060-rh73/facts.yaml) `RH-73`, [6061](dct4/6061-rh74/facts.yaml) `RH-74`, [6061](dct4/6061-rh98/facts.yaml) `RH-98` |
| 3 | UPP4M v3 / UPP4M v4.3 | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) | 128 Mbit NOR + 16 Mbit PSRAM combo | colour 128 x 128 (130 x 130 glass) | S40 | [2610](dct4/2610-rh86/facts.yaml) `RH-86`, [2610](dct4/2610-rh87/facts.yaml) `RH-87`, [2626](dct4/2626-rm291/facts.yaml) `RM-291` |
| 3 | UPP8M v1.x | UEM (v4.x, v6.0) | the TDMA RF sets | 64 Mbit NOR | monochrome 96 x 65 | S30 | [6340](dct4/6340-npm2nx/facts.yaml) `NPM-2NX`, [6340i](dct4/6340i-rh13/facts.yaml) `RH-13`, [6360](dct4/6360-npw2nx/facts.yaml) `NPW-2NX` |
| 3 | UPP8M v2.x | UEM (v4.x, v6.0) | the CDMA RF sets | 64 Mbit NOR | monochrome 96 x 65 | S30 | [6370](dct4/6370-nhp2fx/facts.yaml) `NHP-2FX`, [6385](dct4/6385-nhp2ax/facts.yaml) `NHP-2AX`, [8280](dct4/8280-rh10/facts.yaml) `RH-10` |
| 3 | UPP8M v4.x | UEMEK | HELGO85 / HELGO86 (EDGE) | 128 Mbit NOR + 16 Mbit PSRAM combo | colour 128 x 160 (132 x 162 glass) / a second display | S40 2nd | [6101](dct4/6101-rm76/facts.yaml) `RM-76`, [6101b](dct4/6101b-rm77/facts.yaml) `RM-77`, [6103](dct4/6103-rm161/facts.yaml) `RM-161` |
| 3 | UPP_WD2 v3.2 | UEMEK / UEME | HELGO85 / HELGO86 (EDGE) | 128 Mbit NOR / SDRAM | colour 176 x 208 / a panel on the 8-bit parallel display interface (DIF) | S60 2nd FP1 | [6260](dct4/6260-rm25/facts.yaml) `RM-25`, [7610](dct4/7610-rh51/facts.yaml) `RH-51`, [7610b](dct4/7610b-rh52/facts.yaml) `RH-52` |
| 3 | the die behind ASIC id 2293 | [U] | [U] | [U] | colour 128 x 160 (132 x 162 glass) | S30 | [1661](dct4/1661-rh121/facts.yaml) `RH-121`, [1662](dct4/1662-rh122/facts.yaml) `RH-122`, [5030](dct4/5030-rm524/facts.yaml) `RM-524` |

### Rare combinations: `dct4/`

With builds read, and alone in their combination:

| Product types | Main ASIC | PMIC | RF | Memory | Display | UI | Carried by |
|---:|---|---|---|---|---|---|---|
| 1 | TIKU v1.2x (WCDMA) | UEME | HELGO73A / the WCDMA RF set (TEX, REX, HEX) | 128 Mbit NOR / SDRAM / NAND flash | colour 128 x 160 (132 x 162 glass) / a panel on the 8-bit parallel display interface (DIF) | S40 1st | [7600](dct4/7600-nmm3/facts.yaml) `NMM-3` |
| 1 | TIKU v1.2x (WCDMA) | UEMK / AEM | HELGO73A / the WCDMA RF set (TEX, REX, HEX) | 64 Mbit NOR / SDRAM | colour 128 x 160 (132 x 162 glass) | S40 1st | [6650](dct4/6650-nhm1/facts.yaml) `NHM-1` |
| 1 | TIKU v1.2x (WCDMA) | [U] | [U] | [U] | colour 128 x 160 (132 x 162 glass) | S40 1st | [6651](dct4/6651-nmm1/facts.yaml) `NMM-1` |
| 1 | TIKUEDGE v1.x | UEME | HELGO73A | 128 Mbit NOR / SDRAM / NAND flash | colour 128 x 128 (130 x 130 glass) / a panel on the 8-bit parallel display interface (DIF) | S40 2nd | [6230](dct4/6230-rh12/facts.yaml) `RH-12` |
| 1 | TIKUEDGE v1.x | UEME | HELGO73A | SDRAM / NAND flash | colour 128 x 128 (130 x 130 glass) / a panel on the 8-bit parallel display interface (DIF) | S40 2nd | [6230b](dct4/6230b-rh28/facts.yaml) `RH-28` |
| 1 | TIKUEDGE v1.x | UEMEK | HELGO85 / HELGO86 (EDGE) | 128 Mbit NOR / SDRAM / NAND flash | colour 208 x 208 | S40 3rd FP1 | [8800 Sirocco](dct4/8800-sirocco-rm165/facts.yaml) `RM-165` |
| 1 | TIKUEDGE v1.x | UEMEK | HELGO85 / HELGO86 (EDGE) | 32 Mbit NOR / SDRAM / NAND flash | colour 128 x 160 (132 x 162 glass) / a second display / a panel on the 8-bit parallel display interface (DIF) | S40 2nd | [7270](dct4/7270-rm8/facts.yaml) `RM-8` |
| 1 | TIKUEDGE v1.x | UEMEK | a Helgo the documents do not version | 128 Mbit NOR / SDRAM / NAND flash | colour 208 x 104 | S40 2nd | [7280](dct4/7280-rm14/facts.yaml) `RM-14` |
| 1 | TIKUEDGE v1.x / TIKUEDGE v2.0 | UEMEK | HELGO85 / HELGO86 (EDGE) | 128 Mbit NOR / SDRAM / NAND flash | colour 128 x 160 (132 x 162 glass) | S40 3rd | [6111](dct4/6111-rm82/facts.yaml) `RM-82` |
| 1 | TIKUEDGE v1.x / TIKUEDGE v2.0 | UEMEK | a Helgo the documents do not version | 128 Mbit NOR / SDRAM / NAND flash | colour 208 x 208 / a panel on the 8-bit parallel display interface (DIF) | S40 2nd | [6230i](dct4/6230i-rm72/facts.yaml) `RM-72` |
| 1 | TIKUEDGE v1.x / TIKUEDGE v2.0 | [U] | [U] | [U] | [U] | S40 2nd | [6230i](dct4/6230i-rm73/facts.yaml) `RM-73` |
| 1 | TIKUEDGE v2.0 | UEMEK | HELGO85 / HELGO86 (EDGE) | 128 Mbit NOR / SDRAM / NAND flash | colour 208 x 104 | S40 2nd | [7380](dct4/7380-rm111/facts.yaml) `RM-111` |
| 1 | UPP2M v2.x | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) | 128 Mbit NOR + 16 Mbit PSRAM combo | colour 96 x 68 (98 x 70 glass) | S30 | [1600b](dct4/1600b-rh65/facts.yaml) `RH-65` |
| 1 | UPP4M v3 | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) | 128 Mbit NOR + 16 Mbit PSRAM combo | colour 128 x 128 (130 x 130 glass) | S40 2nd | [6030](dct4/6030-rm74/facts.yaml) `RM-74` |
| 1 | UPP4M v3 | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) | 64 Mbit NOR + 16 Mbit PSRAM combo | colour 128 x 128 (130 x 130 glass) | S40 2nd | [6030b](dct4/6030b-rm225/facts.yaml) `RM-225` |
| 1 | UPP4M v3 | UEMCLite (LITTI, Liteplus) | [U] | 128 Mbit NOR | colour 128 x 160 (132 x 162 glass) | S40 2nd | [6060](dct4/6060-rh97/facts.yaml) `RH-97` |
| 1 | UPP8M v1.x | UEM (v4.x, v6.0) | Mjoelner (PMB3346, PMB3347) | 64 Mbit NOR | monochrome 84 x 24 (a cover display) | car handset | [610](dct4/610-tfe4/facts.yaml) `TFE-4` |
| 1 | UPP8M v1.x | UEMK / UEM (v4.x, v6.0) | Mjoelner (PMB3346, PMB3347) | 64 Mbit NOR | monochrome 96 x 65 | S30 | [6310i](dct4/6310i-npl1/facts.yaml) `NPL-1` |
| 1 | UPP8M v2.x | UEM (v4.x, v6.0) | HLGA618A (Helga) | 128 Mbit NOR | colour 128 x 128 (130 x 130 glass) | S40 1st | [7210](dct4/7210-nhl4/facts.yaml) `NHL-4` |
| 1 | UPP8M v2.x | UEMK | HAGAR 5 | 32 Mbit NOR | a display the documents read do not size | none (terminal) | [30](dct4/30-tme3/facts.yaml) `TME-3` |
| 1 | UPP8M v2.x | UEMK | HELGO73A | 128 Mbit NOR | colour 128 x 128 (130 x 130 glass) | S40 1st | [3300](dct4/3300-nem1/facts.yaml) `NEM-1` |
| 1 | UPP8M v2.x | UEMK | HLGA618A (Helga) | 128 Mbit NOR + 8 Mbit SRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [6610i](dct4/6610i-rm37/facts.yaml) `RM-37` |
| 1 | UPP8M v2.x | UEMK | HLGA618A (Helga) | 64 Mbit NOR + 4 Mbit SRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [5100](dct4/5100-npm6x/facts.yaml) `NPM-6X` |
| 1 | UPP8M v2.x | UEMK | HLGA618A (Helga) | 64 Mbit NOR / SRAM | colour 128 x 128 (130 x 130 glass) | S40 1st | [5100](dct4/5100-npm6/facts.yaml) `NPM-6` |
| 1 | UPP8M v2.x | UEMK | Mjoelner (PMB3346, PMB3347) | 128 Mbit NOR + 8 Mbit SRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [6108](dct4/6108-rh4/facts.yaml) `RH-4` |
| 1 | UPP8M v2.x | UEMK | Mjoelner (PMB3346, PMB3347) | 32 Mbit NOR | colour 128 x 128 (130 x 130 glass) | S40 | [2600b](dct4/2600b-rh60/facts.yaml) `RH-60` |
| 1 | UPP8M v2.x | UEMK | Mjoelner (PMB3346, PMB3347) | 64 Mbit NOR + 4 Mbit SRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [6100](dct4/6100-npl2/facts.yaml) `NPL-2` |
| 1 | UPP8M v2.x | UEMK / UEM (v4.x, v6.0) | HAGAR 5 | 64 Mbit NOR + 4 Mbit SRAM combo | colour 96 x 65 | S40 1st | [8910i](dct4/8910i-nhm4nx/facts.yaml) `NHM-4NX` |
| 1 | UPP8M v2.x | UEMK / UEM (v4.x, v6.0) | HLGA618A (Helga) | 128 Mbit NOR | colour 128 x 128 (130 x 130 glass) | S40 1st | [6610](dct4/6610-nhl4u/facts.yaml) `NHL-4U` |
| 1 | UPP8M v2.x | UEMK / UEM (v4.x, v6.0) | Mjoelner (PMB3346, PMB3347) | 32 Mbit NOR | colour 128 x 128 (130 x 130 glass) | S40 | [2600](dct4/2600-rh59/facts.yaml) `RH-59` |
| 1 | UPP8M v2.x | UEMK / UEMC | Mjoelner (PMB3346, PMB3347) | 64 Mbit NOR | colour 128 x 128 (130 x 130 glass) | S40 1st | [2651](dct4/2651-rh54/facts.yaml) `RH-54` |
| 1 | UPP8M v2.x | UEMK / UEMC | Mjoelner (PMB3346, PMB3347) | 64 Mbit NOR + 16 Mbit UtRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [2650](dct4/2650-rh53/facts.yaml) `RH-53` |
| 1 | UPP8M v2.x | UEMK / UEMC | Mjoelner (PMB3346, PMB3347) | 64 Mbit NOR + 4 Mbit SRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [3100](dct4/3100-rh19/facts.yaml) `RH-19` |
| 1 | UPP8M v2.x | UEMK / UEMC | the TDMA RF sets | 64 Mbit NOR | colour 128 x 128 (130 x 130 glass) | S40 1st | [6560](dct4/6560-rh25/facts.yaml) `RH-25` |
| 1 | UPP8M v2.x / UPP8M v1.x | UEMK / UEM (v4.x, v6.0) | HAGAR 5 | 64 Mbit NOR | monochrome 96 x 65 | S30 | [6510](dct4/6510-npm9/facts.yaml) `NPM-9` |
| 1 | UPP8M v2.x / UPP8M v1.x | UEMK / UEM (v4.x, v6.0) | HAGAR 5 | 64 Mbit NOR + 4 Mbit SRAM combo | monochrome 84 x 48 | S30 | [8910](dct4/8910-nhm4/facts.yaml) `NHM-4` |
| 1 | UPP8M v2.x / UPP8M v1.x | UEMK / UEM (v4.x, v6.0) / UEME | Mjoelner (PMB3346, PMB3347) | 64 Mbit NOR | monochrome 84 x 24 (a cover display) | car handset | [616](dct4/616-rv1/facts.yaml) `RV-1` |
| 1 | UPP8M v2.x / UPP8M v3.x | UEMK_EDGE / UEMK | HELGO73A | 128 Mbit NOR + 8 Mbit SRAM combo | colour 128 x 128 (130 x 130 glass) / a second display | S40 1st | [7200](dct4/7200-rh23/facts.yaml) `RH-23` |
| 1 | UPP8M v3.x | UEMEK | HELGO85 / HELGO86 (EDGE) | 128 Mbit NOR | colour 128 x 128 (130 x 130 glass) | S40 2nd | [7260](dct4/7260-rm17/facts.yaml) `RM-17` |
| 1 | UPP8M v3.x | UEMK | HELGO73A | 128 Mbit NOR + 8 Mbit SRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [3300b](dct4/3300b-nem2/facts.yaml) `NEM-2` |
| 1 | UPP8M v3.x | UEMK | HELGO73A | 64 Mbit NOR + 4 Mbit SRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [6200](dct4/6200-npl3/facts.yaml) `NPL-3` |
| 1 | UPP8M v3.x | UEMK_EDGE | HELGO73A | 128 Mbit NOR + 8 Mbit SRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [6220](dct4/6220-rh20/facts.yaml) `RH-20` |
| 1 | UPP8M v3.x | UEMK_EDGE | HELGO73A | 64 Mbit NOR + 4 Mbit SRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [3200](dct4/3200-rh31/facts.yaml) `RH-31` |
| 1 | UPP8M v3.x | UEMK_EDGE | HONI56F (Honi) | 128 Mbit NOR + 16 Mbit UtRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [6810](dct4/6810-rm2/facts.yaml) `RM-2` |
| 1 | UPP8M v3.x / OMAP1510 (HELEN) | UEMK_EDGE | HELGO73A | 32 Mbit NOR / SDRAM / NAND flash | colour 176 x 208 / a panel on the 8-bit parallel display interface (DIF) | S60 2nd FP1 | [6620](dct4/6620-nhl12/facts.yaml) `NHL-12` |
| 1 | UPP8M v3.x / UPP8M v4.x | UEMK_EDGE / UEMC | HELGO73A | 64 Mbit NOR + 4 Mbit SRAM combo | colour 128 x 128 (130 x 130 glass) | S40 1st | [3200](dct4/3200-rh30/facts.yaml) `RH-30` |
| 1 | UPP8M v3.x / UPP8M v4.x / OMAP1510 (HELEN) | UEMK_EDGE | HELGO85 / HELGO86 (EDGE) | 32 Mbit NOR / SDRAM / NAND flash / DiskOnChip (MDOC) | colour 640 x 320 | S90 | [7710](dct4/7710-rm12/facts.yaml) `RM-12` |
| 1 | UPP8M v4.x | UEMC | HELGO73A | 128 Mbit NOR + 16 Mbit UtRAM combo | colour 128 x 128 (130 x 130 glass) | S40 2nd | [6822](dct4/6822-rm69/facts.yaml) `RM-69` |
| 1 | UPP8M v4.x | UEMEK | HELGO85 / HELGO86 (EDGE) | 128 Mbit NOR | colour 128 x 128 (130 x 130 glass) | S40 2nd | [6020b](dct4/6020b-rm31/facts.yaml) `RM-31` |
| 1 | UPP8M v4.x | UEMEK | HELGO85 / HELGO86 (EDGE) | 128 Mbit NOR + 16 Mbit PSRAM combo | colour 128 x 128 (130 x 130 glass) | S40 2nd | [5140i](dct4/5140i-rm104/facts.yaml) `RM-104` |
| 1 | UPP8M v4.x / OMAP1510 (HELEN) / StUF (stacked UPP + flash) | UEMEK | HONI56F (Honi) | 64 Mbit NOR / SDRAM / NAND flash / DiskOnChip (MDOC) | colour 640 x 200 / a second display | S80 2.0 | [9300i](dct4/9300i-ra8/facts.yaml) `RA-8` |
| 1 | UPP8M v6.x | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) | 128 Mbit NOR | colour 128 x 160 (132 x 162 glass) | S40 5th | [7070 Prism](dct4/7070-prism-rh116/facts.yaml) `RH-116` |
| 1 | UPP8M v6.x | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) | 128 Mbit NOR | colour 240 x 320 / the Haze display interface chip | S40 5th FP1 | [7100 Supernova](dct4/7100-supernova-rm438/facts.yaml) `RM-438` |
| 1 | UPP_WD2 v2.x | UEM (v4.x, v6.0) / AEM | HAGAR 5 | 128 Mbit NOR / SDRAM | colour 176 x 208 / a panel on the 8-bit parallel display interface (DIF) | S60 1st | [7650](dct4/7650-nhl2na/facts.yaml) `NHL-2NA` |
| 1 | UPP_WD2 v2.x | UEMK | Mjoelner (PMB3346, PMB3347) | 64 Mbit NOR / SDRAM | colour 176 x 208 | S60 1st | [3600](dct4/3600-nhm10/facts.yaml) `NHM-10` |
| 1 | UPP_WD2 v2.x | UEMK | Mjoelner (PMB3346, PMB3347) | 64 Mbit NOR / SDRAM | colour 176 x 208 / a panel on the 8-bit parallel display interface (DIF) | S60 1st | [N-Gage](dct4/n-gage-nem4/facts.yaml) `NEM-4` |
| 1 | UPP_WD2 v2.x / UPP_WD2 v3.2 | UEMK | Mjoelner (PMB3346, PMB3347) | 64 Mbit NOR / SDRAM | colour 176 x 208 | S60 1st | [3650](dct4/3650-nhl8/facts.yaml) `NHL-8` |
| 1 | UPP_WD2 v2.x / UPP_WD2 v3.2 | UEMK | Mjoelner (PMB3346, PMB3347) | 64 Mbit NOR / SDRAM | colour 176 x 208 / a panel on the 8-bit parallel display interface (DIF) | S60 2nd | [6600](dct4/6600-nhl10/facts.yaml) `NHL-10` |
| 1 | UPP_WD2 v3.2 | UEMEK | HELGO85 / HELGO86 (EDGE) | 128 Mbit NOR / SDRAM | colour 176 x 208 / a panel on the 8-bit parallel display interface (DIF) | S60 2nd FP1 | [3230](dct4/3230-rm51/facts.yaml) `RM-51` |
| 1 | a UPP die no document read names | [U] | [U] | 128 Mbit NOR | colour 128 x 160 (132 x 162 glass) | S40 5th | [2680 slide](dct4/2680-slide-rm500/facts.yaml) `RM-500` |
| 1 | a UPP die no document read names | [U] | [U] | 16 Mbit NOR | monochrome 84 x 48 | S30 | [1260](dct4/1260-nkw1/facts.yaml) `NKW-1` |
| 1 | a UPP die no document read names | [U] | [U] | 32 Mbit NOR | a display the documents read do not size | none (terminal) | [31](dct4/31-tme4/facts.yaml) `TME-4` |
| 1 | a UPP die no document read names | [U] | [U] | 64 Mbit NOR | a display the documents read do not size | car handset | [810](dct4/810-tfe4r/facts.yaml) `TFE-4R` |
| 1 | a UPP die no document read names | [U] | [U] | [U] | monochrome 96 x 65 | S30 | [1101](dct4/1101-rh75/facts.yaml) `RH-75` |
| 1 | the die behind ASIC id 2293 | [U] | [U] | [U] | monochrome 96 x 68 | S30 | [1202](dct4/1202-rh112/facts.yaml) `RH-112` |

### Main ASIC by PMIC: `bb5/`

Product types that carry both, by the documents and the images; a type with alternatives counts in each cell.

| Main ASIC | Retu | Tahvo | VILMA / AVILMA / AVILMAS | BETTY | Gazoo | Pearl | Menelaus | Touareg | Loviisa (Broadcom BCM59036) | no PMIC read | all |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| RAPGSM v1.1 | 30 | 30 | 2 | 2 | · | · | · | · | · | · | 32 |
| RAP3G v2.x | 17 | 17 | · | · | · | · | · | · | · | · | 17 |
| RAP3G v3.0 | 5 | 5 | · | · | · | · | · | · | · | · | 5 |
| RAP3GS v2.0 | · | · | 32 | 30 | · | · | 4 | · | · | · | 32 |
| RAP3GS v3.02 | · | · | 3 | 3 | · | · | · | · | · | · | 3 |
| RAPS v3.0x | · | · | 18 | 18 | · | · | · | · | · | · | 18 |
| RAPS2 / RAP3GS2 v4 | · | · | · | · | 7 | 7 | · | · | · | · | 9 |
| RAPIDO v1.1x | · | · | 9 | 9 | · | · | · | · | · | · | 9 |
| RAPIDO YAWE v1.1x | · | · | 45 | 45 | · | · | 7 | 2 | · | · | 45 |
| RAPUYAMA v1.1x | · | · | · | · | 22 | 17 | · | · | · | · | 28 |
| a RAP die no document names | · | · | · | · | · | · | · | · | · | 3 | 3 |
| Juno (Broadcom BCM21351) | · | · | · | · | · | · | · | · | 5 | · | 5 |
| HELEN3 (OMAP1710) | 14 | 14 | 10 | 10 | · | · | · | · | · | · | 24 |
| OMAP2420 | · | · | 11 | 9 | · | · | 11 | · | · | · | 11 |
| Nomadik STn8815 | · | · | 2 | 2 | · | · | · | 2 | · | · | 2 |

### Platform recipes: `bb5/`

121 distinct combinations of main ASIC, PMIC, RF IC, memory arrangement and display over 204 product types; 80 of them are carried by one product type alone. Those carried by three or more:

| Product types | Main ASIC | PMIC | RF | Memory | Display | UI | Carried by |
|---:|---|---|---|---|---|---|---|
| 7 | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) | burst NOR on the cellular engine / DDR SDRAM | colour 128 x 160 (132 x 162 glass) | S40, S40 3rd, S40 3rd FP2 | [3109 classic](bb5/3109-classic-rm274/facts.yaml) `RM-274`, [3110 classic](bb5/3110-classic-rm237/facts.yaml) `RM-237`, [5200](bb5/5200-rm174/facts.yaml) `RM-174`, [5200](bb5/5200-rm181/facts.yaml) `RM-181` and 3 more |
| 6 | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM | colour 176 x 208 | S60 2nd FP2, S60 2nd FP3 | [6630](bb5/6630-rm1/facts.yaml) `RM-1`, [6680](bb5/6680-rm36/facts.yaml) `RM-36`, [6681](bb5/6681-rm57/facts.yaml) `RM-57`, [N70](bb5/n70-rm84/facts.yaml) `RM-84` and 2 more |
| 6 | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) | burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 | S40, S40 3rd FP2 | [6300](bb5/6300-rm217/facts.yaml) `RM-217`, [6300](bb5/6300-rm222/facts.yaml) `RM-222`, [6300i](bb5/6300i-rm337/facts.yaml) `RM-337`, [6301](bb5/6301-rm322/facts.yaml) `RM-322` and 2 more |
| 6 | RAPUYAMA v1.1x | Gazoo | Vapaus | DDR SDRAM / MuxOneNAND ('M3') | colour 320 x 240 (landscape) | S60 3rd FP2 | [5630 XpressMusic](bb5/5630-xpressmusic-rm431/facts.yaml) `RM-431`, [6720 classic](bb5/6720-classic-rm424/facts.yaml) `RM-424`, [6720 classic](bb5/6720-classic-rm564/facts.yaml) `RM-564`, [6730 classic](bb5/6730-classic-rm547/facts.yaml) `RM-547` and 2 more |
| 5 | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | burst NOR on the cellular engine / DDR SDRAM | colour 128 x 160 (132 x 162 glass) / colour 240 x 320 | S40, S40 5th | [3610 fold](bb5/3610-fold-rm429/facts.yaml) `RM-429`, [6263](bb5/6263-rm207/facts.yaml) `RM-207`, [6267](bb5/6267-rm210/facts.yaml) `RM-210`, [6555](bb5/6555-rm271/facts.yaml) `RM-271` and 1 more |
| 5 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 | S60 3rd FP1, S60 3rd FP2 | [6760 slide](bb5/6760-slide-rm573/facts.yaml) `RM-573`, [E51](bb5/e51-rm244/facts.yaml) `RM-244`, [E66](bb5/e66-rm343/facts.yaml) `RM-343`, [E66](bb5/e66-rm345/facts.yaml) `RM-345` and 1 more |
| 5 | RAPUYAMA v1.1x | Gazoo | Vapaus | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 | S40 6th Ed., S60 3rd FP2 | [6700 classic](bb5/6700-classic-rm470/facts.yaml) `RM-470`, [6700 slide](bb5/6700-slide-rm576/facts.yaml) `RM-576`, [6700 slide](bb5/6700-slide-rm577/facts.yaml) `RM-577`, [E5-00](bb5/e5-00-rm632/facts.yaml) `RM-632` and 1 more |
| 4 | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 | S40 5th, S40 5th FP1 | [3120 classic](bb5/3120-classic-rm364/facts.yaml) `RM-364`, [3120 classic](bb5/3120-classic-rm365/facts.yaml) `RM-365`, [3120 classic](bb5/3120-classic-rm366/facts.yaml) `RM-366`, [6212 classic](bb5/6212-classic-rm396/facts.yaml) `RM-396` |
| 4 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | DDR SDRAM / MuxOneNAND ('M3') | colour 320 x 240 (landscape) | S60 3rd FP1, S60 3rd FP2 | [5320 XpressMusic](bb5/5320-xpressmusic-rm409/facts.yaml) `RM-409`, [5320 XpressMusic](bb5/5320-xpressmusic-rm416/facts.yaml) `RM-416`, [5320 XpressMusic](bb5/5320-xpressmusic-rm417/facts.yaml) `RM-417`, [6110 Navigator](bb5/6110-navigator-rm122/facts.yaml) `RM-122` |
| 4 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus | DDR SDRAM / MuxOneNAND ('M3') / eMMC | colour 640 x 360 (nHD) | S60 5th | [N97 mini](bb5/n97-mini-rm553/facts.yaml) `RM-553`, [N97 mini](bb5/n97-mini-rm555/facts.yaml) `RM-555`, [X6-00](bb5/x6-00-rm551/facts.yaml) `RM-551`, [X6-00](bb5/x6-00-rm559/facts.yaml) `RM-559` |
| 4 | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | RF9006 / RF9009 | burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 / Epson S1D13771 graphics engine | S40, S40 5th, S40 5th FP1 | [3600 slide](bb5/3600-slide-rm352/facts.yaml) `RM-352`, [7310 Supernova](bb5/7310-supernova-rm378/facts.yaml) `RM-378`, [7310 Supernova](bb5/7310-supernova-rm379/facts.yaml) `RM-379`, [7610 Supernova](bb5/7610-supernova-rm354/facts.yaml) `RM-354` |
| 4 | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | [U] | burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 | S40, S40 5th, S40 5th Ed. FP1 | [5130 XpressMusic](bb5/5130-xpressmusic-rm495/facts.yaml) `RM-495`, [5220 XpressMusic](bb5/5220-xpressmusic-rm410/facts.yaml) `RM-410`, [5220 XpressMusic](bb5/5220-xpressmusic-rm411/facts.yaml) `RM-411`, [7210 Supernova](bb5/7210-supernova-rm436/facts.yaml) `RM-436` |
| 4 | RAPUYAMA v1.1x | Gazoo / Pearl | the Linko RF set | SDRAM / DDR SDRAM / MuxOneNAND ('M3') / eMMC | colour 640 x 360 (nHD) | Symbian^3 | [C7-00](bb5/c7-00-rm675/facts.yaml) `RM-675`, [E6-00](bb5/e6-00-rm609/facts.yaml) `RM-609`, [E7-00](bb5/e7-00-rm626/facts.yaml) `RM-626`, [N8-00](bb5/n8-00-rm596/facts.yaml) `RM-596` |
| 3 | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | burst NOR on the cellular engine / DDR SDRAM / eMMC | colour 240 x 320 | S40 (edition [U]), S40 5th | [6500 classic](bb5/6500-classic-rm265/facts.yaml) `RM-265`, [7900 Prism](bb5/7900-prism-rm264/facts.yaml) `RM-264`, [8800 Arte](bb5/8800-arte-rm233/facts.yaml) `RM-233` |
| 3 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 / colour 320 x 240 (landscape) | S60 3rd FP1 | [E71](bb5/e71-rm346/facts.yaml) `RM-346`, [E71](bb5/e71-rm357/facts.yaml) `RM-357`, [E71](bb5/e71-rm407/facts.yaml) `RM-407` |
| 3 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | colour 320 x 240 (landscape) | S60 3rd FP1 | [6120 classic](bb5/6120-classic-rm243/facts.yaml) `RM-243`, [6121 classic](bb5/6121-classic-rm308/facts.yaml) `RM-308`, [6124 classic](bb5/6124-classic-rm422/facts.yaml) `RM-422` |
| 3 | RAPUYAMA v1.1x | Gazoo / Pearl | Vapaus | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 | S60 3rd FP2 | [E52](bb5/e52-rm469/facts.yaml) `RM-469`, [E52](bb5/e52-rm481/facts.yaml) `RM-481`, [E55](bb5/e55-rm482/facts.yaml) `RM-482` |

### Rare combinations: `bb5/`

With builds read, and alone in their combination:

| Product types | Main ASIC | PMIC | RF | Memory | Display | UI | Carried by |
|---:|---|---|---|---|---|---|---|
| 1 | Juno (Broadcom BCM21351) | Loviisa (Broadcom BCM59036) | [U] | DDR SDRAM / MuxOneNAND ('M3') | [U] | S40 6th Ed. | [7020](bb5/7020-rm497/facts.yaml) `RM-497` |
| 1 | Juno (Broadcom BCM21351) | Loviisa (Broadcom BCM59036) | [U] | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 | S40 6th Ed. | [2710 Navigation Edition](bb5/2710-navigation-edition-rm586/facts.yaml) `RM-586` |
| 1 | Juno (Broadcom BCM21351) | Loviisa (Broadcom BCM59036) | [U] | NAND flash / DDR SDRAM / MuxOneNAND ('M3') | colour 320 x 240 (landscape) | S40 6th [S] | [C3-00](bb5/c3-00-rm614/facts.yaml) `RM-614` |
| 1 | RAP3G v2.x | Retu / Tahvo | [U] | burst NOR on the cellular engine | [U] | S40 3rd | [6288](bb5/6288-rm268/facts.yaml) `RM-268` |
| 1 | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku | NAND flash / burst NOR on the cellular engine | [U] | S60 2nd FP2 | [6682](bb5/6682-rm58/facts.yaml) `RM-58` |
| 1 | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku | NAND flash / burst NOR on the cellular engine / DDR SDRAM | a second display / colour 320 x 240 (landscape) | S60 3rd | [N71](bb5/n71-rm112/facts.yaml) `RM-112` |
| 1 | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku | NAND flash / burst NOR on the cellular engine / DDR SDRAM / the N91's hard disk | colour 176 x 208 | S60 3rd | [N91](bb5/n91-rm158/facts.yaml) `RM-158` |
| 1 | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM | a second display / colour 352 x 416 | S60 2nd FP3 | [N90](bb5/n90-rm42/facts.yaml) `RM-42` |
| 1 | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 / a second display | S60 3rd | [N71](bb5/n71-rm67/facts.yaml) `RM-67` |
| 1 | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / the N91's hard disk | colour 176 x 208 | S60 3rd | [N91](bb5/n91-rm43/facts.yaml) `RM-43` |
| 1 | RAP3G v2.x / RAP3G v3.0 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) / PIHI RF module | SDRAM / burst NOR on the cellular engine | colour 320 x 240 (landscape) | S40 3rd | [6280](bb5/6280-rm78/facts.yaml) `RM-78` |
| 1 | RAP3G v2.x / RAP3G v3.0 | Retu / Tahvo | [U] | burst NOR on the cellular engine | [U] | S40 3rd | [6282](bb5/6282-rm79/facts.yaml) `RM-79` |
| 1 | RAP3G v3.0 | Retu / Tahvo | PIHI RF module | SDRAM / burst NOR on the cellular engine | [U] | S40 3rd FP1 | [6151](bb5/6151-rm200/facts.yaml) `RM-200` |
| 1 | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | SDRAM / burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 | S40 3rd | [7390](bb5/7390-rm140/facts.yaml) `RM-140` |
| 1 | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | Ahne (AHNE301A / 400A / 401A) / PIHI RF module | NAND flash / burst NOR on the cellular engine / DDR SDRAM | a second display / colour 320 x 240 (landscape) / Epson S1D13742 / 13743 / 13745 / 13747 display controllers | S60 3rd | [N92](bb5/n92-rm100/facts.yaml) `RM-100` |
| 1 | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | NAND flash / burst NOR on the cellular engine / DDR SDRAM | colour 128 x 160 (132 x 162 glass) / colour 240 x 320 / a second display | S60 3rd | [N75](bb5/n75-rm128/facts.yaml) `RM-128` |
| 1 | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | NAND flash / burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 | S60 3rd | [E65](bb5/e65-rm208/facts.yaml) `RM-208` |
| 1 | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | PIHI RF module | NAND flash / burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 / Epson S1D13742 / 13743 / 13745 / 13747 display controllers | S60 3rd | [N77](bb5/n77-rm194/facts.yaml) `RM-194` |
| 1 | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | PIHI RF module | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 | S60 3rd | [N73](bb5/n73-rm133/facts.yaml) `RM-133` |
| 1 | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | PIHI RF module | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM | colour 352 x 416 / Epson S1D13742 / 13743 / 13745 / 13747 display controllers | S60 3rd | [N80](bb5/n80-rm92/facts.yaml) `RM-92` |
| 1 | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | [U] | NAND flash / burst NOR on the cellular engine | [U] | S60 3rd | [N80](bb5/n80-rm91/facts.yaml) `RM-91` |
| 1 | RAP3GS v2.0 / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | PIHI RF module | NAND flash / burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 | S60 3rd | [N93](bb5/n93-rm55/facts.yaml) `RM-55` |
| 1 | RAP3GS v2.0 / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | [U] | NAND flash / burst NOR on the cellular engine | colour 240 x 320 / a second display | S60 3rd | [N93](bb5/n93-rm153/facts.yaml) `RM-153` |
| 1 | RAP3GS v2.0 / OMAP2420 | VILMA / AVILMA / AVILMAS / Menelaus | PIHI RF module | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 | S60 3rd | [N93i](bb5/n93i-rm156/facts.yaml) `RM-156` |
| 1 | RAP3GS v2.0 / OMAP2420 | VILMA / AVILMA / AVILMAS / Menelaus | [U] | NAND flash / burst NOR on the cellular engine | colour 240 x 320 | S60 3rd | [N93i](bb5/n93i-rm157/facts.yaml) `RM-157` |
| 1 | RAP3GS v3.02 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | burst NOR on the cellular engine / DDR SDRAM | colour 128 x 160 (132 x 162 glass) / colour 240 x 320 | S40 5th | [6600 fold](bb5/6600-fold-rm325/facts.yaml) `RM-325` |
| 1 | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM | colour 320 x 240 (landscape) | S40 3rd FP1 | [8600 Luna](bb5/8600-luna-rm164/facts.yaml) `RM-164` |
| 1 | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | colour 320 x 240 (landscape) | S60 3rd | [E62](bb5/e62-rm88/facts.yaml) `RM-88` |
| 1 | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) | SDRAM / burst NOR on the cellular engine | colour 240 x 320 | S40 3rd | [7370](bb5/7370-rm70/facts.yaml) `RM-70` |
| 1 | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) | SDRAM / burst NOR on the cellular engine | colour 320 x 240 (landscape) | S40 3rd | [6270](bb5/6270-rm56/facts.yaml) `RM-56` |
| 1 | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) | burst NOR on the cellular engine / DDR SDRAM | colour 176 x 208 | S60 3rd | [3250](bb5/3250-rm38/facts.yaml) `RM-38` |
| 1 | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) | burst NOR on the cellular engine / DDR SDRAM | colour 208 x 208 | S60 3rd | [5500 Sport](bb5/5500-sport-rm86/facts.yaml) `RM-86` |
| 1 | RAPGSM v1.1 | Retu / Tahvo | [U] | burst NOR on the cellular engine | [U] | S40 3rd | [6136](bb5/6136-rm106/facts.yaml) `RM-106` |
| 1 | RAPGSM v1.1 | VILMA / AVILMA / AVILMAS / BETTY | Ahne (AHNE301A / 400A / 401A) | burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 | S40 5th | [7500 Prism](bb5/7500-prism-rm249/facts.yaml) `RM-249` |
| 1 | RAPGSM v1.1 | VILMA / AVILMA / AVILMAS / BETTY | [U] | burst NOR on the cellular engine | [U] | S40 5th | [7500 Prism](bb5/7500-prism-rm250/facts.yaml) `RM-250` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | DDR SDRAM / MuxOneNAND ('M3') | colour 128 x 160 (132 x 162 glass) / colour 320 x 240 (landscape) | S60 3rd FP2 | [6650 fold](bb5/6650-fold-rm400/facts.yaml) `RM-400` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 / Epson S1D13742 / 13743 / 13745 / 13747 display controllers | S60 3rd FP2 | [N79](bb5/n79-rm348/facts.yaml) `RM-348` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | DDR SDRAM / MuxOneNAND ('M3') | colour 320 x 240 (landscape) / Epson S1D13742 / 13743 / 13745 / 13747 display controllers | S60 3rd FP2 | [6210 Navigator](bb5/6210-navigator-rm367/facts.yaml) `RM-367` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | DDR SDRAM / MuxOneNAND ('M3') | colour 320 x 240 (landscape) / Epson S1D13742 / 13743 / 13745 / 13747 display controllers / Epson S1D13771 graphics engine | S60 3rd FP2 | [6220 classic](bb5/6220-classic-rm328/facts.yaml) `RM-328` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | DDR SDRAM / MuxOneNAND ('M3') | colour 640 x 360 (nHD) | S60 5th | [5230](bb5/5230-rm588/facts.yaml) `RM-588` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | DDR SDRAM / MuxOneNAND ('M3') | colour 640 x 360 (nHD) / Epson S1D13771 graphics engine | S60 5th | [5800 XpressMusic](bb5/5800-xpressmusic-rm356/facts.yaml) `RM-356` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) / Vapaus | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 / Epson S1D13742 / 13743 / 13745 / 13747 display controllers / Epson S1D13771 graphics engine | S60 3rd FP2 | [N85](bb5/n85-rm333/facts.yaml) `RM-333` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) / Vapaus | DDR SDRAM / MuxOneNAND ('M3') | colour 320 x 240 (landscape) / Epson S1D13742 / 13743 / 13745 / 13747 display controllers | S60 3rd FP2 | [5730 XpressMusic](bb5/5730-xpressmusic-rm465/facts.yaml) `RM-465` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 / Epson S1D13742 / 13743 / 13745 / 13747 display controllers / Epson S1D13771 graphics engine | S60 3rd FP2 | [N85](bb5/n85-rm334/facts.yaml) `RM-334` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus | DDR SDRAM / MuxOneNAND ('M3') | colour 640 x 360 (nHD) | S60 5th | [C6-00](bb5/c6-00-rm612/facts.yaml) `RM-612` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus | NAND flash / DDR SDRAM / MuxOneNAND ('M3') / eMMC | colour 640 x 360 (nHD) / Epson S1D13771 graphics engine | S60 5th | [N97](bb5/n97-rm505/facts.yaml) `RM-505` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus | SDRAM / NAND flash / DDR SDRAM / MuxOneNAND ('M3') / eMMC | colour 240 x 320 / Epson S1D13742 / 13743 / 13745 / 13747 display controllers / Epson S1D13771 graphics engine | S60 3rd FP2 | [N86 8MP](bb5/n86-8mp-rm484/facts.yaml) `RM-484` |
| 1 | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | [U] | MuxOneNAND ('M3') | [U] | S60 3rd FP1 | [E51](bb5/e51-rm426/facts.yaml) `RM-426` |
| 1 | RAPIDO YAWE v1.1x / Nomadik STn8815 | VILMA / AVILMA / AVILMAS / BETTY / Touareg | Ahneus (AHNEUS203A / 204A) | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / eMMC | colour 240 x 320 | S60 3rd FP2 | [N96](bb5/n96-rm247/facts.yaml) `RM-247` |
| 1 | RAPIDO YAWE v1.1x / Nomadik STn8815 | VILMA / AVILMA / AVILMAS / BETTY / Touareg | [U] | NAND flash / burst NOR on the cellular engine | colour 240 x 320 | S60 3rd FP2 | [N96](bb5/n96-rm472/facts.yaml) `RM-472` |
| 1 | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | Ahneus (AHNEUS203A / 204A) | NAND flash / burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 | S60 3rd FP1 | [N95](bb5/n95-rm245/facts.yaml) `RM-245` |
| 1 | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | Ahneus (AHNEUS203A / 204A) | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 | S60 3rd FP1 | [N82](bb5/n82-rm313/facts.yaml) `RM-313` |
| 1 | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | Ahneus (AHNEUS203A / 204A) | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 / a second display / colour 800 x 352 / Epson S1D13742 / 13743 / 13745 / 13747 display controllers | S60 3rd FP1 | [E90](bb5/e90-ra6/facts.yaml) `RA-6` |
| 1 | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | Ahneus (AHNEUS203A / 204A) | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / eMMC | colour 240 x 320 | S60 3rd FP1 | [N95 8GB](bb5/n95-8gb-rm320/facts.yaml) `RM-320` |
| 1 | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | [U] | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / eMMC | colour 240 x 320 | S60 3rd FP1 | [N95 8GB](bb5/n95-8gb-rm421/facts.yaml) `RM-421` |
| 1 | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | DDR SDRAM / MuxOneNAND ('M3') | colour 640 x 360 (nHD) | S60 5th | [5530 XpressMusic](bb5/5530-xpressmusic-rm504/facts.yaml) `RM-504` |
| 1 | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | NAND flash / DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 | S60 3rd FP1 | [N81](bb5/n81-rm223/facts.yaml) `RM-223` |
| 1 | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | NAND flash / DDR SDRAM / MuxOneNAND ('M3') / eMMC | colour 240 x 320 | S60 3rd FP1 | [N81 8GB](bb5/n81-8gb-rm179/facts.yaml) `RM-179` |
| 1 | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | colour 128 x 160 (132 x 162 glass) / colour 240 x 320 | S60 3rd FP1 | [N76](bb5/n76-rm135/facts.yaml) `RM-135` |
| 1 | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | colour 128 x 160 (132 x 162 glass) / colour 320 x 240 (landscape) | S60 3rd FP1 | [6290](bb5/6290-rm176/facts.yaml) `RM-176` |
| 1 | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | [U] | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 / colour 320 x 240 (landscape) | S60 3rd FP1 | [5700 XpressMusic](bb5/5700-xpressmusic-rm302/facts.yaml) `RM-302` |
| 1 | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | [U] | SDRAM / NAND flash / burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | colour 128 x 160 (132 x 162 glass) / colour 240 x 320 | S60 3rd FP1 | [N76](bb5/n76-rm149/facts.yaml) `RM-149` |
| 1 | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | burst NOR on the cellular engine | [U] | S40 5th FP1 | [2730 classic](bb5/2730-classic-rm579/facts.yaml) `RM-579` |
| 1 | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) | burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 | S40 5th FP1 | [2730 classic](bb5/2730-classic-rm578/facts.yaml) `RM-578` |
| 1 | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | HuginPM (PMB3280) | burst NOR on the cellular engine / DDR SDRAM | colour 128 x 160 (132 x 162 glass) | S40 | [7510 Supernova](bb5/7510-supernova-rm398/facts.yaml) `RM-398` |
| 1 | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | HuginPM (PMB3280) | burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 | S40 6th Ed. | [3720 classic](bb5/3720-classic-rm518/facts.yaml) `RM-518` |
| 1 | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | HuginPM (PMB3280) | burst NOR on the cellular engine / DDR SDRAM | colour 240 x 320 / colour 320 x 240 (landscape) | S40 (3rd ed. by the L3/L4, 6th by the L1/L2) | [6303 classic](bb5/6303-classic-rm443/facts.yaml) `RM-443` |
| 1 | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | RF9006 / RF9009 | burst NOR on the cellular engine | colour 240 x 320 | S40 5th Ed. FP1 | [2700 classic](bb5/2700-classic-rm561/facts.yaml) `RM-561` |
| 1 | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | RF9006 / RF9009 | burst NOR on the cellular engine / DDR SDRAM | colour 128 x 160 (132 x 162 glass) | S40 5th Ed. FP1 | [2690](bb5/2690-rm635/facts.yaml) `RM-635` |
| 1 | RAPS v3.0x / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | PIHI RF module | NAND flash / burst NOR on the cellular engine | [U] | S60 3rd | [N73](bb5/n73-rm132/facts.yaml) `RM-132` |
| 1 | RAPS2 / RAP3GS2 v4 | Gazoo | HuginPM (PMB3280) | burst NOR on the cellular engine / DDR SDRAM / MuxOneNAND ('M3') | colour 320 x 240 (landscape) | S40 (SPR 9.1) | [6303i classic](bb5/6303i-classic-rm638/facts.yaml) `RM-638` |
| 1 | RAPS2 / RAP3GS2 v4 | Gazoo | Vapaus | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 | S40 | [5330 XpressMusic](bb5/5330-xpressmusic-rm615/facts.yaml) `RM-615` |
| 1 | RAPS2 / RAP3GS2 v4 | Gazoo / Pearl | HuginPM (PMB3280) | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 | S40 6th | [X3-00](bb5/x3-00-rm540/facts.yaml) `RM-540` |
| 1 | RAPUYAMA v1.1x | Pearl | Vapaus | DDR SDRAM / MuxOneNAND ('M3') | colour 320 x 240 (landscape) | S60 3rd FP2 | [6710 Navigator](bb5/6710-navigator-rm491/facts.yaml) `RM-491` |
| 1 | RAPUYAMA v1.1x | Pearl | Vapaus | DDR SDRAM / MuxOneNAND ('M3') | colour 320 x 480 (HVGA) | S40 6th | [6260 slide](bb5/6260-slide-rm368/facts.yaml) `RM-368` |
| 1 | RAPUYAMA v1.1x | Pearl | the Linko RF set | DDR SDRAM / MuxOneNAND ('M3') | colour 240 x 320 | S40 6th | [X3-02](bb5/x3-02-rm639/facts.yaml) `RM-639` |
| 1 | RAPUYAMA v1.1x | Pearl | the Linko RF set | MuxOneNAND ('M3') | colour 240 x 320 | S40 6th FP1 | [C3-01](bb5/c3-01-rm640/facts.yaml) `RM-640` |
| 1 | a RAP die no document names | [U] | [U] | MuxOneNAND ('M3') | colour 640 x 360 (nHD) | S60 5th | [5250](bb5/5250-rm684/facts.yaml) `RM-684` |

### Alternatives inside one product type

Product types whose documents or builds give more than one main ASIC, PMIC or RF IC (by hardware id, by board, or by build):

| Product | Type | Main ASIC | PMIC | RF |
|---|---|---|---|---|
| [32](dct4/32-dtx3/facts.yaml) | `DTX-3` | UPP8M v2.x | UEMK / UEM (v4.x, v6.0) | HAGAR 5 |
| [616](dct4/616-rv1/facts.yaml) | `RV-1` | UPP8M v2.x / UPP8M v1.x | UEMK / UEM (v4.x, v6.0) / UEME | Mjoelner (PMB3346, PMB3347) |
| [1100](dct4/1100-rh18/facts.yaml) | `RH-18` | UPP2M v1.0 / UPP2M v2.x | UEMK | Mjoelner (PMB3346, PMB3347) |
| [1100](dct4/1100-rh36/facts.yaml) | `RH-36` | UPP2M v1.0 / UPP2M v2.x | UEMK | Mjoelner (PMB3346, PMB3347) |
| [1100](dct4/1100-rh38/facts.yaml) | `RH-38` | UPP2M v1.0 / UPP2M v2.x | UEMK | Mjoelner (PMB3346, PMB3347) |
| [2300](dct4/2300-rm4/facts.yaml) | `RM-4` | UPP2M v1.0 / UPP2M v2.x | UEMK | Mjoelner (PMB3346, PMB3347) |
| [2300](dct4/2300-rm5/facts.yaml) | `RM-5` | UPP2M v1.0 / UPP2M v2.x | UEMK | Mjoelner (PMB3346, PMB3347) |
| [2600](dct4/2600-rh59/facts.yaml) | `RH-59` | UPP8M v2.x | UEMK / UEM (v4.x, v6.0) | Mjoelner (PMB3346, PMB3347) |
| [2610](dct4/2610-rh86/facts.yaml) | `RH-86` | UPP4M v3 / UPP4M v4.3 | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) |
| [2610](dct4/2610-rh87/facts.yaml) | `RH-87` | UPP4M v3 / UPP4M v4.3 | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) |
| [2626](dct4/2626-rm291/facts.yaml) | `RM-291` | UPP4M v3 / UPP4M v4.3 | UEMCLite (LITTI, Liteplus) | Hugin+ (PMB3258) |
| [2650](dct4/2650-rh53/facts.yaml) | `RH-53` | UPP8M v2.x | UEMK / UEMC | Mjoelner (PMB3346, PMB3347) |
| [2651](dct4/2651-rh54/facts.yaml) | `RH-54` | UPP8M v2.x | UEMK / UEMC | Mjoelner (PMB3346, PMB3347) |
| [3100](dct4/3100-rh19/facts.yaml) | `RH-19` | UPP8M v2.x | UEMK / UEMC | Mjoelner (PMB3346, PMB3347) |
| [3200](dct4/3200-rh30/facts.yaml) | `RH-30` | UPP8M v3.x / UPP8M v4.x | UEMK_EDGE / UEMC | HELGO73A |
| [5140](dct4/5140-npl4/facts.yaml) | `NPL-4` | UPP8M v3.x / UPP8M v4.x | UEMEK | HELGO85 / HELGO86 (EDGE) |
| [5140](dct4/5140-npl5/facts.yaml) | `NPL-5` | UPP8M v3.x / UPP8M v4.x | UEMEK | HELGO85 / HELGO86 (EDGE) |
| [6070](dct4/6070-rm166/facts.yaml) | `RM-166` | UPP8M v4.x / UPP8M v6.x | UEMEK | HELGO85 / HELGO86 (EDGE) |
| [6070b](dct4/6070b-rm167/facts.yaml) | `RM-167` | UPP8M v4.x / UPP8M v6.x | UEMEK | HELGO85 / HELGO86 (EDGE) |
| [6310i](dct4/6310i-npl1/facts.yaml) | `NPL-1` | UPP8M v1.x | UEMK / UEM (v4.x, v6.0) | Mjoelner (PMB3346, PMB3347) |
| [6510](dct4/6510-npm9/facts.yaml) | `NPM-9` | UPP8M v2.x / UPP8M v1.x | UEMK / UEM (v4.x, v6.0) | HAGAR 5 |
| [6560](dct4/6560-rh25/facts.yaml) | `RH-25` | UPP8M v2.x | UEMK / UEMC | the TDMA RF sets |
| [6610](dct4/6610-nhl4u/facts.yaml) | `NHL-4U` | UPP8M v2.x | UEMK / UEM (v4.x, v6.0) | HLGA618A (Helga) |
| [7200](dct4/7200-rh23/facts.yaml) | `RH-23` | UPP8M v2.x / UPP8M v3.x | UEMK_EDGE / UEMK | HELGO73A |
| [7250](dct4/7250-nhl4j/facts.yaml) | `NHL-4J` | UPP8M v2.x | UEMK | HELGO73A / HLGA618A (Helga) |
| [7250i](dct4/7250i-nhl4jx/facts.yaml) | `NHL-4JX` | UPP8M v2.x | UEMK | HELGO73A / HLGA618A (Helga) |
| [7710](dct4/7710-rm12/facts.yaml) | `RM-12` | UPP8M v3.x / UPP8M v4.x / OMAP1510 (HELEN) | UEMK_EDGE | HELGO85 / HELGO86 (EDGE) |
| [8910](dct4/8910-nhm4/facts.yaml) | `NHM-4` | UPP8M v2.x / UPP8M v1.x | UEMK / UEM (v4.x, v6.0) | HAGAR 5 |
| [8910i](dct4/8910i-nhm4nx/facts.yaml) | `NHM-4NX` | UPP8M v2.x | UEMK / UEM (v4.x, v6.0) | HAGAR 5 |
| [9300i](dct4/9300i-ra8/facts.yaml) | `RA-8` | UPP8M v4.x / OMAP1510 (HELEN) / StUF (stacked UPP + flash) | UEMEK | HONI56F (Honi) |
| [9500](dct4/9500-ra2/facts.yaml) | `RA-2` | UPP8M v3.x / UPP8M v4.x / OMAP1510 (HELEN) | UEMK_EDGE / UEMC | HELGO85 / HELGO86 (EDGE) |
| [9500b](dct4/9500b-ra3/facts.yaml) | `RA-3` | UPP8M v3.x / UPP8M v4.x / OMAP1510 (HELEN) | UEMK_EDGE / UEMC | HELGO85 / HELGO86 (EDGE) |
| [3650](dct4/3650-nhl8/facts.yaml) | `NHL-8` | UPP_WD2 v2.x / UPP_WD2 v3.2 | UEMK | Mjoelner (PMB3346, PMB3347) |
| [6260](dct4/6260-rm25/facts.yaml) | `RM-25` | UPP_WD2 v3.2 | UEMEK / UEME | HELGO85 / HELGO86 (EDGE) |
| [6600](dct4/6600-nhl10/facts.yaml) | `NHL-10` | UPP_WD2 v2.x / UPP_WD2 v3.2 | UEMK | Mjoelner (PMB3346, PMB3347) |
| [7610](dct4/7610-rh51/facts.yaml) | `RH-51` | UPP_WD2 v3.2 | UEMEK / UEME | HELGO85 / HELGO86 (EDGE) |
| [7610b](dct4/7610b-rh52/facts.yaml) | `RH-52` | UPP_WD2 v3.2 | UEMEK / UEME | HELGO85 / HELGO86 (EDGE) |
| [7650](dct4/7650-nhl2na/facts.yaml) | `NHL-2NA` | UPP_WD2 v2.x | UEM (v4.x, v6.0) / AEM | HAGAR 5 |
| [6111](dct4/6111-rm82/facts.yaml) | `RM-82` | TIKUEDGE v1.x / TIKUEDGE v2.0 | UEMEK | HELGO85 / HELGO86 (EDGE) |
| [6230i](dct4/6230i-rm72/facts.yaml) | `RM-72` | TIKUEDGE v1.x / TIKUEDGE v2.0 | UEMEK | a Helgo the documents do not version |
| [6230i](dct4/6230i-rm73/facts.yaml) | `RM-73` | TIKUEDGE v1.x / TIKUEDGE v2.0 | [U] | [U] |
| [6650](dct4/6650-nhm1/facts.yaml) | `NHM-1` | TIKU v1.2x (WCDMA) | UEMK / AEM | HELGO73A / the WCDMA RF set (TEX, REX, HEX) |
| [7600](dct4/7600-nmm3/facts.yaml) | `NMM-3` | TIKU v1.2x (WCDMA) | UEME | HELGO73A / the WCDMA RF set (TEX, REX, HEX) |
| [2690](bb5/2690-rm635/facts.yaml) | `RM-635` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | RF9006 / RF9009 |
| [2700 classic](bb5/2700-classic-rm561/facts.yaml) | `RM-561` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | RF9006 / RF9009 |
| [2730 classic](bb5/2730-classic-rm578/facts.yaml) | `RM-578` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [2730 classic](bb5/2730-classic-rm579/facts.yaml) | `RM-579` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [3109 classic](bb5/3109-classic-rm274/facts.yaml) | `RM-274` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [3110 classic](bb5/3110-classic-rm237/facts.yaml) | `RM-237` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [3120 classic](bb5/3120-classic-rm364/facts.yaml) | `RM-364` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [3120 classic](bb5/3120-classic-rm365/facts.yaml) | `RM-365` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [3120 classic](bb5/3120-classic-rm366/facts.yaml) | `RM-366` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [3250](bb5/3250-rm38/facts.yaml) | `RM-38` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [3500 classic](bb5/3500-classic-rm272/facts.yaml) | `RM-272` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [3500 classic](bb5/3500-classic-rm273/facts.yaml) | `RM-273` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [3555](bb5/3555-rm257/facts.yaml) | `RM-257` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | [U] |
| [3555](bb5/3555-rm277/facts.yaml) | `RM-277` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [3555](bb5/3555-rm527/facts.yaml) | `RM-527` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [3600 slide](bb5/3600-slide-rm352/facts.yaml) | `RM-352` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | RF9006 / RF9009 |
| [3610 fold](bb5/3610-fold-rm429/facts.yaml) | `RM-429` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [3710 fold](bb5/3710-fold-rm509/facts.yaml) | `RM-509` | RAPS2 / RAP3GS2 v4 | Gazoo / Pearl | Vapaus |
| [3710 fold](bb5/3710-fold-rm510/facts.yaml) | `RM-510` | RAPS2 / RAP3GS2 v4 | Gazoo / Pearl | Vapaus |
| [3720 classic](bb5/3720-classic-rm518/facts.yaml) | `RM-518` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | HuginPM (PMB3280) |
| [5130 XpressMusic](bb5/5130-xpressmusic-rm495/facts.yaml) | `RM-495` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | [U] |
| [5200](bb5/5200-rm174/facts.yaml) | `RM-174` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [5200](bb5/5200-rm181/facts.yaml) | `RM-181` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [5220 XpressMusic](bb5/5220-xpressmusic-rm410/facts.yaml) | `RM-410` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | [U] |
| [5220 XpressMusic](bb5/5220-xpressmusic-rm411/facts.yaml) | `RM-411` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | [U] |
| [5230](bb5/5230-rm588/facts.yaml) | `RM-588` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [5300](bb5/5300-rm146/facts.yaml) | `RM-146` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [5300](bb5/5300-rm147/facts.yaml) | `RM-147` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [5310 XpressMusic](bb5/5310-xpressmusic-rm303/facts.yaml) | `RM-303` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | RF9006 / RF9009 |
| [5310 XpressMusic](bb5/5310-xpressmusic-rm304/facts.yaml) | `RM-304` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | RF9006 / RF9009 |
| [5320 XpressMusic](bb5/5320-xpressmusic-rm409/facts.yaml) | `RM-409` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [5320 XpressMusic](bb5/5320-xpressmusic-rm416/facts.yaml) | `RM-416` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [5320 XpressMusic](bb5/5320-xpressmusic-rm417/facts.yaml) | `RM-417` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [5500 Sport](bb5/5500-sport-rm86/facts.yaml) | `RM-86` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [5530 XpressMusic](bb5/5530-xpressmusic-rm504/facts.yaml) | `RM-504` | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [5610 XpressMusic](bb5/5610-xpressmusic-rm242/facts.yaml) | `RM-242` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | [U] |
| [5610 XpressMusic](bb5/5610-xpressmusic-rm279/facts.yaml) | `RM-279` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [5700 XpressMusic](bb5/5700-xpressmusic-rm230/facts.yaml) | `RM-230` | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [5700 XpressMusic](bb5/5700-xpressmusic-rm302/facts.yaml) | `RM-302` | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | [U] |
| [5730 XpressMusic](bb5/5730-xpressmusic-rm465/facts.yaml) | `RM-465` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) / Vapaus |
| [5800 XpressMusic](bb5/5800-xpressmusic-rm356/facts.yaml) | `RM-356` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6085](bb5/6085-rm198/facts.yaml) | `RM-198` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6086](bb5/6086-rm188/facts.yaml) | `RM-188` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6086](bb5/6086-rm260/facts.yaml) | `RM-260` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6110 Navigator](bb5/6110-navigator-rm122/facts.yaml) | `RM-122` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6120 classic](bb5/6120-classic-rm243/facts.yaml) | `RM-243` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6121 classic](bb5/6121-classic-rm308/facts.yaml) | `RM-308` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6124 classic](bb5/6124-classic-rm422/facts.yaml) | `RM-422` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6125](bb5/6125-rm178/facts.yaml) | `RM-178` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6131](bb5/6131-rm115/facts.yaml) | `RM-115` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6131 NFC](bb5/6131-nfc-rm216/facts.yaml) | `RM-216` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6136](bb5/6136-rm106/facts.yaml) | `RM-106` | RAPGSM v1.1 | Retu / Tahvo | [U] |
| [6136](bb5/6136-rm199/facts.yaml) | `RM-199` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6151](bb5/6151-rm200/facts.yaml) | `RM-200` | RAP3G v3.0 | Retu / Tahvo | PIHI RF module |
| [6210 Navigator](bb5/6210-navigator-rm367/facts.yaml) | `RM-367` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6212 classic](bb5/6212-classic-rm396/facts.yaml) | `RM-396` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6220 classic](bb5/6220-classic-rm328/facts.yaml) | `RM-328` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6233](bb5/6233-rm145/facts.yaml) | `RM-145` | RAP3G v3.0 | Retu / Tahvo | PIHI RF module |
| [6234](bb5/6234-rm123/facts.yaml) | `RM-123` | RAP3G v3.0 | Retu / Tahvo | PIHI RF module |
| [6263](bb5/6263-rm207/facts.yaml) | `RM-207` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6267](bb5/6267-rm210/facts.yaml) | `RM-210` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6270](bb5/6270-rm56/facts.yaml) | `RM-56` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6280](bb5/6280-rm78/facts.yaml) | `RM-78` | RAP3G v2.x / RAP3G v3.0 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) / PIHI RF module |
| [6282](bb5/6282-rm79/facts.yaml) | `RM-79` | RAP3G v2.x / RAP3G v3.0 | Retu / Tahvo | [U] |
| [6288](bb5/6288-rm268/facts.yaml) | `RM-268` | RAP3G v2.x | Retu / Tahvo | [U] |
| [6290](bb5/6290-rm176/facts.yaml) | `RM-176` | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6300](bb5/6300-rm217/facts.yaml) | `RM-217` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6300](bb5/6300-rm222/facts.yaml) | `RM-222` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6300i](bb5/6300i-rm337/facts.yaml) | `RM-337` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6301](bb5/6301-rm322/facts.yaml) | `RM-322` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6301](bb5/6301-rm323/facts.yaml) | `RM-323` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [6303 classic](bb5/6303-classic-rm443/facts.yaml) | `RM-443` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | HuginPM (PMB3280) |
| [6500 classic](bb5/6500-classic-rm265/facts.yaml) | `RM-265` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6500 slide](bb5/6500-slide-rm240/facts.yaml) | `RM-240` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6555](bb5/6555-rm271/facts.yaml) | `RM-271` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6555](bb5/6555-rm289/facts.yaml) | `RM-289` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6600 fold](bb5/6600-fold-rm325/facts.yaml) | `RM-325` | RAP3GS v3.02 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6600 slide](bb5/6600-slide-rm414/facts.yaml) | `RM-414` | RAP3GS v3.02 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6600i slide](bb5/6600i-slide-rm570/facts.yaml) | `RM-570` | RAP3GS v3.02 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6630](bb5/6630-rm1/facts.yaml) | `RM-1` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [6650 fold](bb5/6650-fold-rm400/facts.yaml) | `RM-400` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [6680](bb5/6680-rm36/facts.yaml) | `RM-36` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [6681](bb5/6681-rm57/facts.yaml) | `RM-57` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [6682](bb5/6682-rm58/facts.yaml) | `RM-58` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [6760 slide](bb5/6760-slide-rm573/facts.yaml) | `RM-573` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [7210 Supernova](bb5/7210-supernova-rm436/facts.yaml) | `RM-436` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | [U] |
| [7230](bb5/7230-rm598/facts.yaml) | `RM-598` | RAPS2 / RAP3GS2 v4 | Gazoo / Pearl | Vapaus |
| [7230](bb5/7230-rm604/facts.yaml) | `RM-604` | RAPS2 / RAP3GS2 v4 | Gazoo / Pearl | Vapaus |
| [7310 Supernova](bb5/7310-supernova-rm378/facts.yaml) | `RM-378` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | RF9006 / RF9009 |
| [7310 Supernova](bb5/7310-supernova-rm379/facts.yaml) | `RM-379` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | RF9006 / RF9009 |
| [7370](bb5/7370-rm70/facts.yaml) | `RM-70` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [7373](bb5/7373-rm209/facts.yaml) | `RM-209` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [7390](bb5/7390-rm140/facts.yaml) | `RM-140` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [7500 Prism](bb5/7500-prism-rm249/facts.yaml) | `RM-249` | RAPGSM v1.1 | VILMA / AVILMA / AVILMAS / BETTY | Ahne (AHNE301A / 400A / 401A) |
| [7500 Prism](bb5/7500-prism-rm250/facts.yaml) | `RM-250` | RAPGSM v1.1 | VILMA / AVILMA / AVILMAS / BETTY | [U] |
| [7510 Supernova](bb5/7510-supernova-rm398/facts.yaml) | `RM-398` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | HuginPM (PMB3280) |
| [7610 Supernova](bb5/7610-supernova-rm354/facts.yaml) | `RM-354` | RAPS v3.0x | VILMA / AVILMA / AVILMAS / BETTY | RF9006 / RF9009 |
| [7900 Prism](bb5/7900-prism-rm264/facts.yaml) | `RM-264` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [8600 Luna](bb5/8600-luna-rm164/facts.yaml) | `RM-164` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [8800 Arte](bb5/8800-arte-rm233/facts.yaml) | `RM-233` | RAP3GS v2.0 | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [C6-00](bb5/c6-00-rm612/facts.yaml) | `RM-612` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus |
| [C6-01](bb5/c6-01-rm718/facts.yaml) | `RM-718` | RAPUYAMA v1.1x | Gazoo / Pearl | the Linko RF set |
| [C7-00](bb5/c7-00-rm675/facts.yaml) | `RM-675` | RAPUYAMA v1.1x | Gazoo / Pearl | the Linko RF set |
| [E6-00](bb5/e6-00-rm609/facts.yaml) | `RM-609` | RAPUYAMA v1.1x | Gazoo / Pearl | the Linko RF set |
| [E7-00](bb5/e7-00-rm626/facts.yaml) | `RM-626` | RAPUYAMA v1.1x | Gazoo / Pearl | the Linko RF set |
| [E50](bb5/e50-rm170/facts.yaml) | `RM-170` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [E50](bb5/e50-rm171/facts.yaml) | `RM-171` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [E51](bb5/e51-rm244/facts.yaml) | `RM-244` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [E51](bb5/e51-rm426/facts.yaml) | `RM-426` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | [U] |
| [E52](bb5/e52-rm469/facts.yaml) | `RM-469` | RAPUYAMA v1.1x | Gazoo / Pearl | Vapaus |
| [E52](bb5/e52-rm481/facts.yaml) | `RM-481` | RAPUYAMA v1.1x | Gazoo / Pearl | Vapaus |
| [E55](bb5/e55-rm482/facts.yaml) | `RM-482` | RAPUYAMA v1.1x | Gazoo / Pearl | Vapaus |
| [E60](bb5/e60-rm49/facts.yaml) | `RM-49` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [E61](bb5/e61-rm89/facts.yaml) | `RM-89` | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | PIHI RF module |
| [E61i](bb5/e61i-rm227/facts.yaml) | `RM-227` | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | PIHI RF module |
| [E62](bb5/e62-rm88/facts.yaml) | `RM-88` | RAPGSM v1.1 | Retu / Tahvo | Ahne (AHNE301A / 400A / 401A) |
| [E63](bb5/e63-rm437/facts.yaml) | `RM-437` | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [E65](bb5/e65-rm208/facts.yaml) | `RM-208` | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [E66](bb5/e66-rm343/facts.yaml) | `RM-343` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [E66](bb5/e66-rm345/facts.yaml) | `RM-345` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [E66](bb5/e66-rm420/facts.yaml) | `RM-420` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [E70](bb5/e70-rm10/facts.yaml) | `RM-10` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [E71](bb5/e71-rm346/facts.yaml) | `RM-346` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [E71](bb5/e71-rm357/facts.yaml) | `RM-357` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [E71](bb5/e71-rm407/facts.yaml) | `RM-407` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [E72](bb5/e72-rm529/facts.yaml) | `RM-529` | RAPUYAMA v1.1x | Gazoo / Pearl | Vapaus |
| [E72](bb5/e72-rm530/facts.yaml) | `RM-530` | RAPUYAMA v1.1x | Gazoo / Pearl | Vapaus |
| [E75](bb5/e75-rm412/facts.yaml) | `RM-412` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) / Vapaus |
| [E75](bb5/e75-rm413/facts.yaml) | `RM-413` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) / Vapaus |
| [E90](bb5/e90-ra6/facts.yaml) | `RA-6` | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | Ahneus (AHNEUS203A / 204A) |
| [N8-00](bb5/n8-00-rm596/facts.yaml) | `RM-596` | RAPUYAMA v1.1x | Gazoo / Pearl | the Linko RF set |
| [N70](bb5/n70-rm84/facts.yaml) | `RM-84` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [N70](bb5/n70-rm99/facts.yaml) | `RM-99` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [N71](bb5/n71-rm67/facts.yaml) | `RM-67` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [N71](bb5/n71-rm112/facts.yaml) | `RM-112` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [N72](bb5/n72-rm180/facts.yaml) | `RM-180` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [N73](bb5/n73-rm132/facts.yaml) | `RM-132` | RAPS v3.0x / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | PIHI RF module |
| [N73](bb5/n73-rm133/facts.yaml) | `RM-133` | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | PIHI RF module |
| [N75](bb5/n75-rm128/facts.yaml) | `RM-128` | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [N76](bb5/n76-rm135/facts.yaml) | `RM-135` | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [N76](bb5/n76-rm149/facts.yaml) | `RM-149` | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | [U] |
| [N77](bb5/n77-rm194/facts.yaml) | `RM-194` | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | PIHI RF module |
| [N78](bb5/n78-rm235/facts.yaml) | `RM-235` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [N78](bb5/n78-rm342/facts.yaml) | `RM-342` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [N79](bb5/n79-rm348/facts.yaml) | `RM-348` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [N80](bb5/n80-rm91/facts.yaml) | `RM-91` | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | [U] |
| [N80](bb5/n80-rm92/facts.yaml) | `RM-92` | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | PIHI RF module |
| [N81](bb5/n81-rm223/facts.yaml) | `RM-223` | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [N81 8GB](bb5/n81-8gb-rm179/facts.yaml) | `RM-179` | RAPIDO v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) |
| [N82](bb5/n82-rm313/facts.yaml) | `RM-313` | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | Ahneus (AHNEUS203A / 204A) |
| [N85](bb5/n85-rm333/facts.yaml) | `RM-333` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Ahneus (AHNEUS203A / 204A) / Vapaus |
| [N85](bb5/n85-rm334/facts.yaml) | `RM-334` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus |
| [N86 8MP](bb5/n86-8mp-rm484/facts.yaml) | `RM-484` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus |
| [N90](bb5/n90-rm42/facts.yaml) | `RM-42` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [N91](bb5/n91-rm43/facts.yaml) | `RM-43` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [N91](bb5/n91-rm158/facts.yaml) | `RM-158` | RAP3G v2.x / HELEN3 (OMAP1710) | Retu / Tahvo | Hinku and Vinku |
| [N92](bb5/n92-rm100/facts.yaml) | `RM-100` | RAP3GS v2.0 / HELEN3 (OMAP1710) | VILMA / AVILMA / AVILMAS / BETTY | Ahne (AHNE301A / 400A / 401A) / PIHI RF module |
| [N93](bb5/n93-rm55/facts.yaml) | `RM-55` | RAP3GS v2.0 / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | PIHI RF module |
| [N93](bb5/n93-rm153/facts.yaml) | `RM-153` | RAP3GS v2.0 / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | [U] |
| [N93i](bb5/n93i-rm156/facts.yaml) | `RM-156` | RAP3GS v2.0 / OMAP2420 | VILMA / AVILMA / AVILMAS / Menelaus | PIHI RF module |
| [N93i](bb5/n93i-rm157/facts.yaml) | `RM-157` | RAP3GS v2.0 / OMAP2420 | VILMA / AVILMA / AVILMAS / Menelaus | [U] |
| [N95](bb5/n95-rm159/facts.yaml) | `RM-159` | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | Ahneus (AHNEUS203A / 204A) |
| [N95](bb5/n95-rm160/facts.yaml) | `RM-160` | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | Ahneus (AHNEUS203A / 204A) |
| [N95](bb5/n95-rm245/facts.yaml) | `RM-245` | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | Ahneus (AHNEUS203A / 204A) |
| [N95 8GB](bb5/n95-8gb-rm320/facts.yaml) | `RM-320` | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | Ahneus (AHNEUS203A / 204A) |
| [N95 8GB](bb5/n95-8gb-rm421/facts.yaml) | `RM-421` | RAPIDO YAWE v1.1x / OMAP2420 | VILMA / AVILMA / AVILMAS / BETTY / Menelaus | [U] |
| [N96](bb5/n96-rm247/facts.yaml) | `RM-247` | RAPIDO YAWE v1.1x / Nomadik STn8815 | VILMA / AVILMA / AVILMAS / BETTY / Touareg | Ahneus (AHNEUS203A / 204A) |
| [N96](bb5/n96-rm472/facts.yaml) | `RM-472` | RAPIDO YAWE v1.1x / Nomadik STn8815 | VILMA / AVILMA / AVILMAS / BETTY / Touareg | [U] |
| [N97](bb5/n97-rm505/facts.yaml) | `RM-505` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus |
| [N97 mini](bb5/n97-mini-rm553/facts.yaml) | `RM-553` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus |
| [N97 mini](bb5/n97-mini-rm555/facts.yaml) | `RM-555` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus |
| [X3-00](bb5/x3-00-rm540/facts.yaml) | `RM-540` | RAPS2 / RAP3GS2 v4 | Gazoo / Pearl | HuginPM (PMB3280) |
| [X6-00](bb5/x6-00-rm551/facts.yaml) | `RM-551` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus |
| [X6-00](bb5/x6-00-rm559/facts.yaml) | `RM-559` | RAPIDO YAWE v1.1x | VILMA / AVILMA / AVILMAS / BETTY | Vapaus |
| [X7-00](bb5/x7-00-rm707/facts.yaml) | `RM-707` | RAPUYAMA v1.1x | Gazoo / Pearl | the Linko RF set |

<!-- @generated end overview-recipes -->

In short, generation by generation:

- **DCT-3** is the simplest: one node on every product type but two, three GSM dies and the TDMA and CDMA ones, one
  PMIC, one arrangement of core and DSP. Its two two-node product types are unlike each other and unlike anything in
  the other generations.
- **DCT-4** is three families of one node, and three arrangements with a second: the phones with an OMAP1510 application
  node on XBUS, and the phones with the music DSP on MADI beside a UPP or a WD2.
- **BB5** has five arrangements of nodes and three kinds of application processor behind one link design. Its boards are
  a RAP generation with an energy-management pair or a single chip; most of what differs between its phones is in the
  media and in the parts around the engine.

DCT-4's main ASICs against its PMICs read as a history. UPP8M v1 goes with the first UEM; v2 with UEMK, on the 7210 line
and its relatives; v3 with UEMK_EDGE (the 6220's pairing) and UEMK; v4 with UEMEK and UEMC; v6 with UEMCLite, as do the
small UPPs and the UPPCosto. TIKU goes with UEMEK, the 6230 with UEME; WD2 with UEMK on its first die and with UEMK,
UEMEK or UEME on its second. A cell off that diagonal is a single product type's documents — a sheet titled for another
PMIC, a part changed late in a product's life — and the product's cell keeps both statements. BB5's reads the same way:
Retu and Tahvo go with RAPGSM and RAP3G; VILMA or AVILMA with BETTY with RAP3GS, RAPS, RAPIDO and RAPIDO YAWE; Gazoo or
Pearl with RAPS2 and RAPUYAMA; and an application processor brings a power IC of its own only from the OMAP2420 on. On
DCT-3 every MAD goes with CCONT.

The recipes show how much of the library is a few boards sold under many names: the largest group is the late low-end
line (UPP8M v6.x, UEMCLite, Hugin+, a 256 + 32 Mbit combo, a 128 x 160 panel). The rare combinations are the three
WCDMA phones, the 6230i's two boards and the Communicators.

**A product type is not one board.** The same type changes its main ASIC revision at a hardware id, takes a
second-source flash, or is built on two boards with different memory; a build's accepted ASIC ids say which dies its
image runs on.

## 5. What the census added, and what it contradicts

The DCT-4 census (`census:dct4`):

- **Added**: the builds, by digest, for every product type it read; the DSP programs by digest; the accepted ASIC ids
  per build; the block tables; the RAM the images size (which agrees with the documents on every TIKU and WD2 product
  type compared; the N-Gage's cores carry maps of both sizes); nine product types the images name beside a type the
  record lists; the family of four product types no document placed; the auxiliary DSP images of the 3300 and the
  N-Gage, which ship in the packages.
- **Settled**: the designators. The images carry `NHM-8`, `NKC-1` and `NHL-2NA`, and never the other spellings the
  record has for them; three rows of the record are strings out of flash file names, not products.
- **Contradicts the record**: its "ARM7TDMI for every UPP die" meets the memory-management set-up of section 3; its "all
  images readable but one" meets the builds left encrypted (the early builds of the 1100 and 2300 lines among them); its
  interface "API" for the first UPP8M class meets builds that name MDI.
- **Contradicts the documents**: little. The 7380's builds name the 7280 in their product strings; five GSM product
  types the record counts packages for have none under the library's root.
- **Could not say**: anything of the CDMA shelves, which are locked; which die an ASIC id names; whether UPP8M v6.4 and
  v6.11 differ to the software (one accepted list serves both); a build's variant and status.

The BB5 and DCT-3 census (`census:bb5`, `census:dct3`):

- **Added**: the builds by digest; the core class by the code; the DSP programs; a BB5 image's devices, where its table
  of contents sits and its partitions by name; the loaders; the DCT-3 flash layout; and the DCT-4 packages those two
  libraries hold, which went to their `dct4/` folders.
- **Contradicts the record**: its "no DSP code in the DCT-3 packages" meets the run of C54x code in every MCU image; its
  HELEN2 for the N91 meets an OMAP1710 flash algorithm and documents that say HELEN3; its table of contents "in four
  places" meets ten; its MMC device "not in the corpus" meets the files that address one. (The documents, not the
  census, correct its inter-processor link "described nowhere": section 2.)
- **Contradicts the documents**: the five Juno phones' software names a driver for another part number of the die's
  maker than their documents print; the phones on an OMAP1610 flash algorithm accept hardware ids spelled as the
  OMAP1710's.
- **Could not say**: what the RAPUYAMA phones' second DSP partition holds; anything of the packages it only listed;
  which silicon revision an ASIC-id entry is; what the protocol on the inter-processor link is.

## 6. Car phones, terminals and other platforms

Car phones and terminals (`identity.category`) have the same cells and files as the phones.

<!-- @generated begin overview-outside: `cargo xtask catalog gen` -->
| Category | Product types | With builds read | Families | Examples |
|---|---:|---:|---|---|
| car-phone | 4 | 4 | mad, upp | [610](dct4/610-tfe4/facts.yaml) `TFE-4`, [616](dct4/616-rv1/facts.yaml) `RV-1`, [810](dct4/810-tfe4r/facts.yaml) `TFE-4R`, [6090](dct3/6090-nme3/facts.yaml) `NME-3` |
| terminal | 6 | 5 | mad, unknown, upp, wd2 | [30](dct4/30-tme3/facts.yaml) `TME-3`, [31](dct4/31-tme4/facts.yaml) `TME-4`, [32](dct4/32-dtx3/facts.yaml) `DTX-3`, [Card Phone 2.0](dct3/card-phone-2-0-rpm1/facts.yaml) `RPM-1`, [D211](dct4/d211-dte1/facts.yaml) `DTE-1` and 1 more |

| On the shelves, of another platform | Model | Platform | The census |
|---|---|---|---|
| `NAM-1` | 3610 | DCT-3 | four packages on its shelf of the DCT-4 library: DCT-3 installers, their flash files not Phoenix containers; the DCT-3 collection holds none of it and no reading read its documents (its archive holds schematics only), so it has no dct3/ folder |
| `NHE-1` | 2110 | older | three packages on its shelf, no flash image a reader identifies |
| `NHE-4` | 2110i | older | one package on its shelf, no flash image a reader identifies |
| `RH-125` | 1616 | later | 49 packages on its shelf: they open, and no file in them is a flash image the readers know |
| `RM-647` | 1280 | later | 13 packages on its shelf: they open, and no file in them is a flash image the readers know |
| `RM-653` | 1800 | later | 24 packages on its shelf: they open, and no file in them is a flash image the readers know |
| `RM-607` | C1-01 / C1-03 | other: Infineon X-GOLD 213 by the documents | flat files with a version block naming the product, no Phoenix container: kept as images of another generation, not builds (3 packages read); the documents: an X-GOLD 213 single chip with the RF, PMU and FM on the die (reading:bb5) |
| `RM-608` | C1-01 / C1-03 | other: Infineon X-GOLD 213 by the documents | as RM-607 (one L1/L2 manual and one schematic set for both types): flat files with a version block, no Phoenix container |
| `RM-704` | C2-00 | other: Infineon X-GOLD 213 by the documents | flat files with a version block, no Phoenix container; the documents: an X-GOLD 213 'Quantum' engine, dual SIM (reading:bb5) |
| `RM-799` | Asha 201 | other: Infineon X-GOLD 213 by the documents | its one package is a RAR archive, which the census does not open; the documents: an X-GOLD 213 class (reading:bb5) |
| `RM-689` | C1-00 | unknown (Series 30; a single chip supposed) | flat files with a version block, no Phoenix container; no document names its chip (an L1/L2 manual only) |
| `RM-643` | C1-02 | unknown (Series 40) | its staged packages open to nothing a reader identifies as a platform; no document names its chip (an L1/L2 manual only) |
| `RM-713` | X1-01 | unknown (Series 30, dual SIM) | flat files with a version block, no Phoenix container; no document names its chip (an L1/L2 manual only) |
| `RM-732` | X1-00 | unknown (Series 30) | flat files with a version block, no Phoenix container; no document names its chip (an L1/L2 manual only) |
| `NHE-8` | 3110 | older: DCT-2 by its own manual | two packages (7.11, 8.50): a version block over code that is not ARM's, recorded with its identity and no platform; the manual: 'DCT2 core technology' -- a Hitachi H8/3001, a DSP and a system ASIC |
| `NME-2X` | 6080 / 6081 (NME-2) | older: a car phone of the generation before DCT-3 | one flash file twice and a service-software installer: a version block over code that is not ARM's; the documents: a Hitachi H8/536, an AT&T DSP1616 with its own ROM and a system ASIC |
| `RAE-1` | 9000 / 9000i | older: the 9000 Communicator's PDA software | two PDA software updates (GEOS files, a batch file for RAE1SERV): no flash image a reader identifies; the documents: a Hitachi H8 engine and an Intel 386-class PDA system chip |
| `HF-20` | car kit | not a phone: a car kit's firmware | two packages (3.360, 4.450): images no platform claims |
| `NHC-1XN` | unknown | unknown: two images of the 'crypted V' form | two files of 267,284 bytes, enciphered: no profile serves the form; no service archive and no row of the hardware matrix carries the designator |
<!-- @generated end overview-outside -->

The products of other platforms have no entry in the inventory, since no generation of the catalog is theirs: the
low-end phones of 2010 and 2011 on an Infineon chip set or on one no source read names, whose files are no container the
census reads; the products older than DCT-3; a car kit's firmware. The 3610 is a DCT-3 phone whose packages are on the
DCT-4 library's shelves alone, with no document read, so it is a row of the last table too.

## 7. What is unknown

<!-- @generated begin overview-open: `cargo xtask catalog gen` -->

Questions in the products' files: 393 open (154 close by census, 55 close by documents, 103 close by firmware, 81 close by hardware), 33 of them narrowed by the census; 23 answered. Conflicts kept, both statements each: 153 of the record with the documents, 77 of the images with the record or the documents, 101 of Nokia's documents with each other.
<!-- @generated end overview-open -->

Beyond the table, the questions that cross product types:

- **The core behind the memory-management set-up** of the first UPP8M and the CDMA builds (section 3). A unit of an 8310
  or a 3510, or a read of where that code is called from, would settle it.
- **The die behind ASIC id `2293`.** Its images are plain UPP images by every probe; no document was read for three of
  its four product types.
- **UPPCosto's radio.** The die holds most of the radio, and no RF IC is on the board: what the software drives in its
  place is not read.
- **What WD2's two generations of boot code pair with.** The later one tests the main id register's part number; which
  die carries which core only the hardware can say.
- **What separates the nine product types the images added** from the types whose builds they share. No document of
  theirs was read.
- **The CDMA shelves.** Most CDMA product types have their only firmware behind a lock, and five locked shelves are
  named for a model whose type designator no source gives (the 2272, 6165, 6276, 8280i and 2115): they have no folder,
  and are listed with the locked shelves in [the index](README.md#corrections-to-the-record).
- **What runs on BB5's inter-processor link.** The wires are drawn; no document read names the protocol.
- **The cores and the DSP of RAP3G, RAP3GS and RAPS**, which no document names: the images give a class, not a part. The
  same holds for the OMAP2420's and the Nomadik's cores.
- **The second DSP partition of the RAPUYAMA phones**, and what the Symbian^3 phones' multimedia processor runs.
- **DCT-3's DSP ROM.** Its behaviour is in no package; only the code the MCU uploads beside it is.
- **The BB5 product types read from a sample**: their firmware cells describe the packages staged, not every release,
  and one product type is known from its archive's listing alone.

## 8. The limits of this page

- **The hardware lists are a reading.** Each product's list was made by matching part names and classes in the
  statements of its cells, leaving out a statement that negates the part or keeps it for another product type, and then
  joining what the builds say. A class item hides differences between its members; a part a document never names is
  not listed; a statement misread is a row misplaced. The cells are the facts, and a row here is a pointer to them.
- **Counts are of product types**, not of phones sold or of boards. Two type designators of one phone for two markets
  count twice.
- **BB5's and DCT-3's lists are as deep as their sources.** Outside a subset, the BB5 product types' documents were read
  at the depth of their key-components tables and schematic labels, not chapter by chapter (`reading:bb5`), and a
  product type whose documents are a sibling's carries the sibling's parts as a derived statement. A link between two
  nodes is listed where a document read names it, so a two-node product type without one is a document not read, not a
  board without the link.
- **A display's class is its raster** and a memory's its size: the controller and the die are in the cells where a
  document names them, and in the display drivers a build carries.
