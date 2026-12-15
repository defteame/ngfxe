<!-- SPDX-License-Identifier: MPL-2.0 -->

# The `upp` family

The `upp` family covers the DCT-4 phones on Nokia's UPP line of main ASICs. This page is for whoever works on the
family: what ngfxe builds of it, the phones it registers, what the next phones need, and the early UPP of the 8310.

The family's facts (its dies, companions, radios and panels) are
[the product catalog's page](../../../src/product-catalog/data/dct4/family-upp.md). What each of its phones costs to
emulate is [hardware coverage](../hardware-coverage.md).

## What ngfxe builds of it

The family is built and on by default: its products crate `ngfxe-products-upp`, its node crate `ngfxe-node-upp` and the
assembly's feature `upp`.

A phone of the family whose parts are all modelled is data: a folder of the products crate, which
`cargo xtask new-product` starts from its catalog folder ([adding a phone](../../guide/adding-a-phone.md)).

The node crate `ngfxe-node-upp` composes:

- the ARM7TDMI core (`ngfxe-cpu-arm`);
- the UPP's blocks (`ngfxe-ip-upp`);
- the UEM (`ngfxe-pmic-uem`);
- the board's part models (the `ngfxe-part-*` crates);
- the DSP behind the MDI window.

The DSP runs its own code on the Lead3 (LLE), or the stand-in (`ngfxe-dsp-hle-mdi`) runs for the programs it admits. In
LLE the DSP is `ngfxe-subsys-lead3`, with the megacell's blocks of `ngfxe-ip-lead3` and the C55x core of
`ngfxe-cpu-c55x`, its program translated by `ngfxe-xlat-c55x`.

The factory (`ngfxe-emu-factory`) lays each build's die by its pairing's procedure.

What the family's crates model is its `Capabilities`, against which the catalogue judges every board.
`ngfxe_products_upp::CAPABILITIES` holds the UPP line, the UPP8M dies, the ARM7TDMI, the Lead3, the stand-in in the MDI
slot, the UEM lineage, the model keys, Helgo's bands, the lay procedures and one node.

## The phones registered

| Product | Its catalog folder |
|---|---|
| the 6220 `RH-20` | [6220-rh20](../../../src/product-catalog/data/dct4/6220-rh20/facts.yaml) |
| the 6610i `RM-37` | [6610i-rm37](../../../src/product-catalog/data/dct4/6610i-rm37/facts.yaml) |
| the 7250i `NHL-4JX` | [7250i-nhl4jx](../../../src/product-catalog/data/dct4/7250i-nhl4jx/facts.yaml) |
| the 3220 `RH-37` | [3220-rh37](../../../src/product-catalog/data/dct4/3220-rh37/facts.yaml) |
| the 5140 `NPL-5` | [5140-npl5](../../../src/product-catalog/data/dct4/5140-npl5/facts.yaml) |
| the 3100 `RH-19` | [3100-rh19](../../../src/product-catalog/data/dct4/3100-rh19/facts.yaml) |
| the 8310 `NHM-7` | [8310-nhm7](../../../src/product-catalog/data/dct4/8310-nhm7/facts.yaml) |

Their boards, builds and each build's state are the products crate's. The catalogue's tests hold each to its catalog
folder through the lists `cargo xtask catalog gen` writes (`ngfxe-catalogue`'s `tests/product_catalog/`).

## What the next phones need

What a phone of the family still needs is in [hardware coverage](../hardware-coverage.md): its cost class, and what each
model still to write unlocks. The architecture designs each for the first phone that needs it:

- the UPP line's RF ICs (`design:upp-rf`) and companion chips (`design:upp-companions`);
- the factory's lay procedures (`design:factory`);
- the display models (`design:displays`);
- part substitution (`design:part-substitution`);
- the block revisions and the SoC as data (`design:soc-as-data`);
- a board's bands as the board's data (`design:architecture`).

## Early UPP bring-up

What the 8310's bring-up found about its early UPP, for whoever works on a phone of its age. Most of it was measured on
firmware 06.04; the build ngfxe tests is 06.20.

The [8310's catalog folder](../../../src/product-catalog/data/dct4/8310-nhm7/facts.yaml) places UPP8M v1.1 beside a UEM
and 64 Mbit NOR, with one MiB of internal PDRAM and no external RAM. The v06.04 firmware has its ARM boot branch at
`0x01000100` and probes the NOR through the `0x09000000` raw alias. The `0x0120` ASIC ID is a candidate from the package
and the DCT4 reference boot. The v1.1's PLL, TESTIF wiring and DSP memory mapping still need its own captures.

### The flash

The v06.04 NOR routine accepts the `0001/227E/0010` reply at its flash configuration probe and reaches `main()`. The
6610i's NOR reply instead causes a flash configuration reset in the same run.

The service parts list names 4341207 as a 64 Mbit part. Its exact vendor and erase geometry are unconfirmed. The
bring-up models the 64 KiB erase units of the DCT4 reference and reuses the UPP model's tentative write timing.

### The boot ROM

In v06.04, the Thumb caller at `0x012D47A6` sets LR from PC and branches through the Thumb ROM pointer with `BX`. An
instruction trace reaches `0x00840000` with the even LR value `0x012D47AA`.

Returning with `BX LR` changed the instruction set and the firmware reported an undefined instruction. Returning with
`MOV PC, LR` reached the next Thumb ROM call at `0x0084000E`, also with an even LR.

Preserving Thumb at the service returns allowed both calls to complete in the early boot probe. The v1.1 profile uses
that convention. The ROM's factory-data decoding is still a placeholder shared with the other UPP profiles.

### The board

The LA5 HW 8.01–8.02 board uses the `uem-4.4` register model (with UEMK_EDGE's register file) for its UEM v4.4, the LK5
key matrix and an 84 × 48 page-addressed panel. The power key must be held through startup.

The product catalog gives the BLB-2 battery a capacity of 750 mAh. The board's BSI reading of 414 comes from a 68 kΩ
BLB-2 resistor and a 100 kΩ pull-up on a ten-bit ADC.

The firmware writes the panel's whole glass, 84 × 48 dots. The bars at its left edge are the signal's and those at its
right edge the battery's. In a menu the scroll bar stands at the right edge [C:run]. The precise controller variant
remains open.

### The RF IC

The LA5 HW 8.01–8.02 board fits HAGAR 5 at N600 (part 4370781, LA5 parts list issue 13.2). The NHM-7 schematic routes
its RF bus to the UPP and reset to GenIO 6.

The v06.04 scan supplies the measurements behind
[the HAGAR 5 model](../../../src/emulator/libs/hardware/ngfxe-part-rf/src/hagar.rs). Register 8's divider words step
through all 174 EGSM900 and all 374 DCS1800 downlink channels.

Register 2 changes with the band. Its all-ones timed write leaves the selected band latched [S]. The firmware's FCCH
window remains open after that write [C:run]. Both the SCU and the timed MFI programs write to the die.

The 8310 DSP initialises a table of nine gain settings [C:fw]. The model interprets their order with the manual's 10 dB
baseband steps and 25/30 dB LNA steps [D]. Absolute gain and the effect of the control words remain provisional.

HAGAR 5 has its own board model key and snapshot section. The measured firmware used no RF-bus reads, so the model needs
no version register response. Earlier HAGAR revisions need their own register evidence.

### On the network

With the v06.04 image and a test SIM, the DSP ranked the cell's carrier first, decoded SCH, read all four BCCH
system-information messages and requested random access [C:run].

The DSP's access burst keeps the downlink divider. With the first-generation Helgo lead (118 quarter bits), fitting the
captured 8310 waveform found the access burst's training sequence 56 quarter bits late, with a 24.94 dB fit [C:run]. The
board's model uses a lead of 62 quarter bits [S].

The receive program after Immediate Assignment writes register 2 with a tracking word (`0x1054` in EGSM900, the form of
the band word with bit 15 clear). The common-channel program sends its corresponding write through the SCU [C:run]. When
the timed program includes a tracking word, the model delays the MFI's first sample by eight symbols [S].

The handset then decodes Location Updating Accept and Channel Release from a cold boot. The BTS decoded 41 uplink bursts
with zero losses through the release [C:run].

At its start the DSP's program asks for two receiver calibration records of 102 and 98 bytes, the permanent memory's
record 1, subrecords 0 and 4. ngfxe's image of v06.20 has neither. The DSP then keeps the gain tables of its own data.
A cell at -62 dBm reads -61 dBm with those tables, and the same with records made for a test [C:run].

During idle wake, the DSP loads a synthesiser initialisation value via the MFI, then queues the serving carrier in SCU's
scheduled registers [C:run]. The CTSI's serial compare clocks the queued divider onto the RF bus. For an access burst in
response to paging, the DSP schedules the corresponding uplink frequency [C:run].

On virtual cell 001-01 at ARFCN 62, the phone sends and receives text messages with acknowledgements. Incoming and
outgoing calls reach the full-rate traffic channel, connect, exchange speech frames and release [C:run].

With GPRS enabled, v06.04 completes GMM attach and activates a PDP context on the `internet` APN. Its WAP browser
renders the virtual operator's home page at `http://10.64.0.1` [C:run]. The gateway address is `10.64.0.1`.

### MBUS and the FBUS cable

The v06.04 boot probes the MBUS transmit control at `0x0601021C`. Its write of bit 15 must complete before the poll at
`0x012D70B0` returns. The model clears the start bit at readback, as in the DCT4 reference. Full serial transfer timing
remains open.

The separate FBUS cable receives a GetModel request (`0x1B 07`) and returns `NHM-7` and `V 06.04` (`0x1B 08`), with both
frames acknowledged [C:run].

### The timer, the MDI and the codec

The v06.04 timer setup at `0x012EA45A` writes `CTSIMTPLR`, reads `CTSIMTCR`, then arms the first compare. The early
profile holds the counter at zero until that first reload, independent of the sleep clock.

The v06.04 MDI descriptor at `0x014E3964` has two 250-word rings, with cursors at `0x050003E8`–`0x050003EE` and frame
count at `0x05000650`–`0x05000652`. The firmware also writes `0x05000FE0` from `0x012CFD38`. The early profile maps a
4 KiB API RAM page, as the DCT4 reference does, so those accesses share RAM with the mailbox.

The UPP8M v1.1 codec starts when the UEM powers an audio path. The v06.04 startup tone leaves `UIFCRCR` untouched, and
the Lead3 reads and writes five words per audio interrupt at 8 kHz [C:run, D].

### Lights, side keys and infrared

The LCD and keypad LEDs share the UEM's KLIGHT output [R: NHM-7 System Module & UI, pp.40–41]. The v06.04 light driver
at `0x012D9C06` maps 0% to zero and 100% to 15 in the high nibble of DriverPWMR [C:fw]. Cold boot steps through that
nibble and a key press writes `0x00F0` while DriverR bit 1 remains clear [C:run]. The early UEM model uses that PWM duty
cycle for both LED groups.

The side volume keys share return R0 and use scan lines S1 (up) and S4 (down). GenIO10 switches the infrared transceiver
through an inverting transistor [R: NHM-7 LA5, sheets 3 and 7].

The v06.04 IrDA driver writes the first SIR byte in the high half of ACCIF's transmit register, then DMA writes the
remaining bytes in the low half. The native IrDA peer transfers a vCard through this path [C:run].

### The charger and headset sockets

The X100 bottom assembly carries separate sockets for the charger and the analogue headset. The board exposes them as
`charger-jack` and `headset-jack` [R: NHM-7 LA5 sheet 2, 8310 User's Guide p.18].

At the headset socket the closed contact ties HEADINT to XEARP, whose idle level is
0.8 V [R: NHM-7 LA5 sheet 2, System Module & UI p.20]. Insertion opens the contact.

The v06.04 accessory classifier takes its headset branch at a HEADINT reading of 736 or higher (`0x01293138`,
`0x01293C04`) [C:fw]. The board models 294 counts with the jack empty and a near-full-scale reading when inserted [D].
The external microphone line also feeds HOOKINT.

### The FM radio

The TEA5757 tuner uses GenIO 8, 11 and 12 for its serial bus, GenIO 27 for MO/ST, and GenIO 3 for its reference
clock [R: NHM-7 System Module & UI p.26]. The tuner feeds the UEM's MIC3 input. The Radio menu enables that route with
`AudioCtrlR` bit 14 set and MicSel zero [C:run].

The v06.04 FM driver configures `CTSIFMCFR` with `0x0056` on this revision and uses about 12.452 kHz per FM divider
count (`0x012D2880`, `0x012D26D2` and `0x012D271E`) [C:fw]. The tuned reference is 13 MHz divided by 174, or 74,713 Hz
rounded to the nearest hertz. The TEA5757 divides this by six for its PLL step [D].

### Its package

Nokia's package for the 8310 holds a main image and language packs, and no content: the pictures, tones and games are in
the main image, and the phone keeps no file system [C].

The language packs are enciphered too. Each pack, at `0x01580000`, is under the cipher and the key of its own build's
MCU image, each halfword at its own flash address [C]. The MCU image's header says which part of the flash the phone
reads in the clear: from `0x01670000` to `0x01800000`, above the packs.

The factory lays the main image and one language pack, deciphered, and leaves the permanent memory erased
([the procedure `dct4-ppm`](../phones-as-data.md#the-factory)). The phone formats it at its first start. The store is
older than the other phones': its pages open with `PMMCAT` [C]. With Nokia's installer in the folder `NGFXE_FIRMWARES`
names:

```sh
ngfxe factory build nhm7-v0620
```

### Running v06.04

Run a local NHM-7 v06.04 MCU+PPM image through the command line with the normal power-on hold and the built-in test SIM:

```sh
ngfxe run /path/to/nhm7-v06.04.fls --sim mini --net off --steps 145M --screenshot nhm7.png
```

The pairing selects `nhm7-0801` automatically. With the test SIM and the Lead3 running its own firmware, v06.04 shows
the Nokia hands animation and reaches the idle screen with *Menu* and *Names* by 145 million steps. That run completed
26 LCD DMA transfers of 503 bytes and recorded no CPU traps.

With `--sim none --steps 300M`, the empty holder reaches *Insert SIM*. The 84 × 48 raster matches the DCT4 reference
capture pixel for pixel. That run completed seven LCD DMA transfers with no CPU traps.

With the test SIM, `--keys 160M:lsk:2M --steps 190M` opens the main menu and displays *Messages*.

To use WAP:

1. Run with `--sim mini --net plmn=001-01,arfcn=62,gprs=1,internet=operator`. The operator sends the profile in two
   binary short messages after registration.
2. Wait for *Service settings received* and choose *Options › Save* to activate it.
3. Open *Services › Home* or hold 0 on the idle screen, then set the phone's clock and date when prompted.

The saved profile activates a PDP context on `internet` and renders the operator's welcome page [C:run].

To set up a profile by hand:

1. Open *Services › Settings* and edit the active service settings.
2. Select *GPRS*.
3. Use `http://10.64.0.1` as the homepage, `internet` as the access point and `10.64.0.1` as the gateway IP.
