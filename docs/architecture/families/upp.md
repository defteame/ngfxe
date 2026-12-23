<!-- SPDX-License-Identifier: MPL-2.0 -->

# The `upp` family

The `upp` family covers the DCT-4 phones on Nokia's UPP line of main ASICs. This page is for whoever works on the
family: what ngfxe builds of it, the phones it registers, what the next phones need, the early UPP of the 8310 and the
UPP2M of the Series 30 phones.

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
`ngfxe_products_upp::CAPABILITIES` holds the UPP line, the UPP8M and UPP2M dies, the ARM7TDMI, the Lead3, the stand-in
in the MDI slot, the UEM lineage, the model keys, Helgo's bands, the lay procedures and one node.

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
| the 6020 `RM-30` | [6020-rm30](../../../src/product-catalog/data/dct4/6020-rm30/facts.yaml) |
| the 2300 `RM-4` | [2300-rm4](../../../src/product-catalog/data/dct4/2300-rm4/facts.yaml) |
| the 1600 `RH-64` | [1600-rh64](../../../src/product-catalog/data/dct4/1600-rh64/facts.yaml) |
| the 1100 `RH-18` | [1100-rh18](../../../src/product-catalog/data/dct4/1100-rh18/facts.yaml) |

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

The 8310 DSP initialises a table of nine gain settings [C:fw]. The model gives them the gains of the DSP's own
per-band tables: 10 dB baseband steps and a 25 dB LNA step in both bands [C:run]. The manual's typical LNA step in
GSM1800 is 30 dB [R], but a phone without factory receive tuning reads its levels by the DSP's defaults. Absolute gain
and the effect of the control words remain provisional.

The chain hands the DSP each sample later than its instant on the air. The HAGAR 5's receive delay is 92 quarter bits
[S, fitted to the centre]. The DSP sets its frame from the FCCH by when the samples reach it (`CTSIFTC` loaded with
`0x238` + 8 x the peak's age), then searches 29 positions for the SCH's training sequence and expects it at the 14th
[C:fw]. Without the delay the first FCCH left the frame about 74 quarter bits early, so the SCH fell outside the search.
The phone then tried again with the failed search's leftover correction, and at -75 dBm it never found the cell. With
92 the first SCH decodes at every level from -50 to -100 dBm, on ARFCN 62 and 700 [C:run]. The System Module gives the
chain but not its latency.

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
`0x012D70B0` returns. The model clears the start bit at readback, as in the DCT4 reference.

The 06.20 sends a broadcast frame on the MBUS 2.3 s after power-on and keeps its processor awake until the frame is
out. The model sends it: a byte written goes out at once and comes straight back, as on the single-wire bus, and CR2
turns the receive and transmit interrupts on and off. Both interrupts are levels made from the USART's registers: its
own (FIQ 11, a byte sent or received) and the bus idle (`0x40A`), high whenever the USART is on [C:fw; the level
inferred]. A byte's time on the bus, bytes from another device and receive errors are not modelled.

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

## The UPP2M

The UPP2M has the UPP8M's blocks and less RAM. The 2300 and the 1100 carry v1.0, the 1600, the 1110, the 1112 and the
2310 carry v2, and later boards of the 2300 carry v2 too. What follows was read in the 2300's firmware (05.60, 06.64 and
08.11, and 07.36 of its sister type RM-5) and in Nokia's documents; the addresses are 08.11's. 08.11 runs on the model,
with the DSP on its own code: it starts, registers with the test network and opens its menus [C:run].

### The die

Nokia's service software names the ASIC id `0x1201` for v1.0 and `0x2201` for v2. The firmware's own table of ids, at
`0x01152908`, lists both among sixteen, and 05.60 has both already [C:fw]. By the id the start sets the core voltage and
one control bit of the power chip (`0x01053066`); it treats the two dies alike otherwise, and so does the 1600's 07.02
[C:fw]. Software before 06.64 doesn't run on v2 [C:fw: the service bulletin for 06.64]; what changed for it isn't found
[U].

The linker's table of the hardware blocks has the UPP8M v2.2 builds' 25 rows, address for address [C:fw].

The part holds 2 Mbit of SRAM, and no board adds any [C:fw]. The firmware uses `0x00000`–`0x21FFF` and
`0xE0000`–`0xEFFFF` and gives `0xF0000`–`0xFFFFF` to the DSP [C:fw]. That is 264 KiB, 8 KiB more than the part has, so
the silicon shows some of it twice. Where is unknown, so the model backs the UPP8M's whole 1 MiB [S].

The firmware reads its own header through the raw window, at `0x0900003A`, as the UPP8M's builds do [C:fw]. It clears 30
bytes at `0x05000FE0` too (`0x010E159E`), so the API RAM's window is 4 KiB here [C:fw].

### The boot ROM's status

The boot ROM gives a status word (`0x0084001D`). The model's word for the UPP8M is `0x0090`, the constant in Nokia's own
PC builds. The 2300 shows more of it [C:fw]:

- Its net monitor asks for bits 4, 1 and 0 each time it draws (`0x010DA978`). With bit 4 it shows every page, with bit 1
  or 0 only some, and with none of the three it turns itself off in the permanent memory.
- "Restore factory settings" turns the net monitor on again (record 46, sub 0). So only the status keeps it off on a
  phone that was sold, and such a phone has none of the three bits [D].
- Its SIM lock asks for bit 7 and refuses without it (`0x010D0F28`).

So the UPP2M's word is `0x0080`. The 1600's 07.02 reads the word in the same way [C:fw].

### The DSP

One Lead3 sits behind the MDI. The firmware's table of its windows, at `0x0115296C`, has the UPP8M's addresses and a
flash window of 2 MiB [C:fw]:

| DSP address | MCU address | What |
|---|---|---|
| `0x040000`–`0x047FFF` | `0x007F8000` | banks 3 to 6 |
| `0x400000`–`0x40FFFF` | `0x000F0000` | bank 8 |
| `0x410000`–`0x41FFFF` | `0x000E0000` | bank 7, the MCU's |
| `0x420000`–`0x43FFFF` | `0x000C0000` | bank 2 |
| `0x800000`–`0x9FFFFF` | `0x01000000` | the flash |

The 1600's builds keep their DSP program as the UPP8M's do. The 2300's from 05.60 on have a later form [C:fw]:

- `0x01000104` holds the DSP address of a list of sections, `0x01000108` the marker `0xFFFF`, `0x0100010A` the length of
  the vectors (`0x00FF`), and the vectors follow.
- A row of the list has three words: the source's distance from the list, the DSP address, and the source's length with
  the kind in the top byte. Kind 0 is a copy, kind 2 is packed (NRV2B), and a zero ends the list.
- The MCU unpacks two sections, to `0x040100` and to `0x400200`, then copies the vectors to `0x007FFF00`, hands banks 2
  to 6 and 8 to the DSP and releases it.

### The DSP's stacks

The DSP's reset handler (`0x8156EC`) copies blocks by a list at `0x0100250C`: source, destination and length, up to a
length of zero. In the 2300's builds the list holds two blocks, the vectors and a piece of code, and the zero is missing
(05.60, 06.64 and 08.11, and 07.36 of RM-5) [C:fw]. So the loop takes the first row of the next table as a third block
and copies 16 K words from data word `0x40` to `0x1000`. This is a fault of the firmware, and the phones start in spite
of it. Two things follow:

- The copy runs inside a call and goes over both of the DSP's stacks, and the call returns all the same. So the return
  address isn't on the stacks: this die's DSP keeps it in two registers (TI's fast return), as TIKU's do [D]. On the
  UPP8M nothing shows which kind it has.
- The copy reads the repeat counter (data word `0x44`) while the counter runs, which TI's manual forbids. The model
  answers the repeats left [S].

The list of the 1600's 07.02 has its zero, and so have the UPP8M's builds [C:fw].

### The flash

The 2300 has 16 Mbit at chip select 0 and the 1600 has 32 Mbit. The board leaves the address lines above the part
unconnected, so the part repeats up to 16 MiB [C:fw: the schematics]. The firmware relies on it: the permanent memory is
addressed at `0x017F0000`–`0x017FFFFF`, the top 64 KiB of the copy below `0x01800000`, in pages of 8 KiB [C:fw].

The firmware's flash table lists parts of Intel, AMD, ST and Samsung [C:fw]. ST's data sheets name four of them:
`0x8823` and `0x88DE` have 16 Mbit, `0x8828` and `0x88DA` have 32 Mbit [C:doc]. The parts lists name a VFBGA44, which is
the package of `0x8823` and `0x8828` [D].

ST's parts take Intel's commands, and each of their banks has a read mode of its own [C:doc]: a bank that has programmed
answers its status until the firmware sends it back to the array, while the others read the array all along. 08.11
counts on it. It writes its permanent memory in the last bank, and its interrupts run from the banks before [C:run].

### The main processor's sound

The phones on the UPP8M make every sound on the DSP. The two firmwares read here make their ringing tones on the main
processor and send the words to the codec interface themselves, by DMA. Key tones, beeps and calls still come from the
DSP. The driver is `hw_wav.c`, at `0x01106DF0` in the 1600's 07.02 and at `0x010E4FB4` in the 2300's 08.11 [C:fw]:

- It sets bit 0 of `UIFCSER` (`0x0601043C`) before its first word and clears it after the last. No build for another die
  touches the register. While the bit is set the interface takes the main processor's words, and the DSP's are not heard
  [S].
- The words are 40,000 a second, as many as the DSP sends (five for each sample at 8 kHz). The layer above brings every
  sound to this rate and counts its time by it.
- It writes the buffer's first word itself. BRAIN's DMA channel 1 brings the rest, from a buffer of 2,400 words in the
  1600 and 3,960 in the 2300.
- The handler of the channel's interrupt never starts the channel again, so the channel runs in a ring [D]. Bits 5 and 3
  of BRAIN's first register (`0x06100000`) belong to it: the driver sets them one after the other before the channel
  starts and leaves them set. The boot's write of `0x2800` clears these two, as the high byte does in BRAIN's other
  enable registers [D]. 07.02 later clears a third in the same way, with `0x0200` [C:run].
- `AudioCtrlR` in the power chip opens the sound's path 3 ms after the first word, and closes it 90 ms before the
  interface is given back [C:run, 07.02].

How many words the interface asks for at a time isn't known. The model asks for five, a frame's [S].

## The 2300

The 2300 is the first Series 30 phone here. Its board is `rm4-0532`, the HWIDs 0532 to 0572, and its build 08.11. The
addresses below are 08.11's.

8.11's image names no content type (no `application/` or `text/`), no Java platform (no MIDP, CLDC or MIDlet), no browser
(no WAP, WML or HTML) and no OBEX. A multimedia message's arrival is a line of its trace alone (`MMS notification
received`, `0x01064BBC`) [C:fw]. Its flash holds the software and the store of records, and no file system [C:run].

### Its package

Nokia's package holds a main image and 30 language packs, and no content: the pictures, tones and games are in the main
image, and the phone keeps no file system [C]. A pack is laid at `0x01170000`, under the main image's cipher and key
[C]. A product code's file names its pack by two letters [C].

The phone formats an erased permanent memory at its first start and writes little more than the security code into it:
no profile, no ringing tone, no volume [C:run]. The full factory set over the FBUS cable writes them all. The package
asks for this one (`FactorySetLevel=0`), and the phone answers every other level without doing anything
(`0x010D1730`) [C:fw]. So the factory lays the image and one pack and sends the full set
([the procedure `dct4-s30`](../phones-as-data.md#the-factory)).

### The 2300's keys

The 2300 has no keypad matrix. Each of its eighteen keys grounds a line of its own [C:fw: the service manual's table of
the keys]:

| Line | Key | | Line | Key | | Pin | Interrupt line | Key |
|---|---|---|---|---|---|---|---|---|
| P0.0 | the Navi key | | P1.0 | 6 | | GenIO 20 | 2 | # |
| P0.1 | 3 | | P1.1 | 4 | | GenIO 21 | 3 | * |
| P0.2 | 9 | | P1.2 | right | | GenIO 25 | 4 | up |
| P0.3 | 8 | | P1.3 | 5 | | GenIO 1 | 5 | 0 |
| P0.4 | down | | P1.4 | C | | GenIO 27 | 6 | 1 |
| P0.5 | 7 | | P1.5 | 2 | | GenIO 28 | 7 | left |

The firmware makes all twelve port lines inputs with a pull-up and a falling-edge interrupt. It routes the six GenIO
interrupt lines with one write to each of the two selector registers and sets mode 1 for all six (`0x010E3B56`) [C:fw].
So mode 1 is the falling edge, and the selectors' slots are six more rows of `ngfxe_ip_upp::pup::LINE_ROUTES`.

### The 2300's light

Two white LEDs light the display and the keys. A transistor on the UEMK's output DLIGHT switches them [C:fw]. The S40
phones' software writes the output's level upside down and switches it with a bit of `DriverR`. The 2300's writes the
level as it is, 15 for full and 0 for dark, and never touches the bit (`0x010E14AC`) [C:fw, C:run]. Nokia's other boards
have an LED driver's enable on the pin, so the same level means the opposite there [D]. The board states which of the two
it has (`LightOutput::DlightLevel`).

### The 2300's radio

The FM receiver's sound goes single ended to the UEMK's MIC3P, which the UEMK routes to the outputs [C:fw]. 08.11 opens
that route for the radio as the 8310's software does on its early UEM: `AudioCtrlR` from `0x9A9C` to `0x7234`, bit 14
set and `MicSel` clear, and its volume steps move the route's amplifiers (`0x7234`, `0x723A`) [C:run]. The UEMK's own
FM input, which the 6220's family uses, stays closed. The board states the wiring (`UemSetup::fm_input`,
`FmInput::Mic3`), and the companion then hears the station by the MIC3 route.

### The 2300's start-up sound

08.11 asks for one sound as it starts, tone `0x15` of its table at `0x01166EA8` (`0x01082676`): one short note, which
the DSP makes. The 1600's 07.02 asks for the same tone [C:run].

08.11 plays no start-up tune. Its tunes are made on the main processor and asked for by number (`0x01082A42`), and
that function's callers ring, sound the alarm clock and a message's alert, and play the choices in the tone settings
[D: the callers read]. None of them runs from power-on to the idle screen, with or without a PIN [C:run], and the user
guide lists no start-up tone among the settings [C:fw: the user guide, issue 1]. The 1600's 07.02 has a call of its own
in its start sequence (`0x0106F4F6`), which plays its ringing tone Wakeup [C:fw, C:run].

### The 96 x 65 monochrome display

The display module has 96 x 65 cells of one bit. Its driver is one of three, for controllers of Philips (OM6218),
Samsung (S6B0727) and ST (STE6596). The start asks the module for its identity, one bit a command (`0xDA` to `0xDD`),
and bits 1 and 0 choose the driver: `10`, `01` and `11`. With any other answer it takes Samsung's (`0x010E0FD4`)
[C:fw]. Which controller a given phone carries is unknown, so the board fits Samsung's [S].

A bit is answered as a byte with the bit in its upper half and its inverse in the lower [C:doc: the data sheet of the
PCF8814, a controller of the same commands]. `0xDF` answers the same way whether the voltage pump works, and the driver
asks for it before it switches the display on [C:fw].

A picture is 9 pages of 96 bytes, sent as one transfer of 864 bytes. The glass shows one row of the last page [C:fw].

## The 1600

The 1600 is the second Series 30 phone here, and the first on the UPP2M's second revision. Its board is `rh64-r1` and
its build 07.02. The addresses below are 07.02's.

### Its package

Nokia's package names three flash files a product code takes: the main image, a language pack, and a NAI file
(`NaiFile1`), each of the same two letters [C]. The pack lies right after the main image, at `0x011D62E0`, and the NAI
file at `0x01380000`; both are under the main image's key [C]. The NAI file is ten `NIFF` chunks, of which six are code
[C]. The phone needs it: without it 07.02 starts and registers, but its main menu is another one, eight plain items in
place of the carousel [C:run]. So the factory lays the NAI file beside the pack ([the procedure
`dct4-s30`](../phones-as-data.md#the-factory)), at its container's base, where a build's pins name one.

The NAI file's last chunk, `VERS`, states its version, its type designator and its letters, as a language pack's banner
does [C]. So a NAI file given loose is matched to its main image and to its pack by what it states, whatever its name.

No product code's file names a tuning record, and none is laid: the DSP keeps its own level tables, and the phone reads
a cell of -62 dBm as -62 [C:run].

### The UEMCLite

The power chip is the UEMCLite, the UEMK's register file with a few differences [C:fw: the field words 07.02's power
chip routines take]:

| What | UEMK | UEMCLite |
|---|---|---|
| `DriverR` (0x10) | switches the lights and the buzzer | not used: an access is an unknown register's |
| the screen light | `DriverR` bit 0, its level in `DriverPWMR` bits 3–0 upside down | `DriverPWMR` bits 3–0 alone, as they are |
| the key light | `DriverR` bit 1 | none: one light chain serves the screen and the keys |
| the buzzer | `DriverR` bit 7 | `BuzzFreqR` bit 14 |
| 0x19, read side | not used | the battery's sample in a transmitted burst |
| the backup cell | yes | none: the clock is lost with the battery |

`VersionR` reads 0, as on the UEMK: what the part answers is not known [U].

### The Hugin+

The RF chip is a HUGIN + (PMB3258): 24-bit words on the RF bus, the register in the low three bits, no reset line, and
nothing ever read back [C:fw]. The synthesiser's divider is exact for every channel of four bands. The receiver's gain
follows the DSP program's own level tables: 54 dB at setting 0, 6 dB a setting, 5 from setting 4 to 5, the upper bands
1 dB above [C:fw]. Its level, the transmit lead and the receive delay are fitted on the emulated board, each to the
middle of what works [S]: the network takes every burst with leads from 44 to 108 quarter bits, and the cell search
finds the cell at every start phase with a delay of 88 [C:run].

### The 98 x 70 colour display

The display module has 98 x 70 cells, and the firmware paints all of them: it opens the whole memory for every picture,
and its pictures reach every edge, a list's highlight from the first column, the battery's outline in the last, the soft
keys' bar in the last row [C:run]. Nokia gives the display as 96 x 68 pixels; whether the cover's window hides the outer
cells is not known. 07.02 tries
two makers' drivers by the identity bytes and runs the ST7628's [C:fw]. At each start of the display it sends a colour
table (`0x2D`) and clears the memory in 8 bits a pixel, then draws in 16; the table is the same straight ramps in every
version read (3.43, 5.53, 7.02), so it changes no picture, and the model counts it and keeps no table [C:run].

### The sound

One 13 mm loudspeaker serves as earpiece, hands-free speaker and ringer [R: the service manual]. The ringing tones and
the start-up tune go through a TPA2010D1 amplifier, which GenIO 14 switches on; key tones and calls reach the
loudspeaker past it, from the power chip's earpiece output [C:fw, C:run]. The amplifier's gain is 24.4 dB [C: the
drawing's 18 kOhm and TI's formula]; the mix plays its path 12 dB up, at which the 1600's ringing tone is as loud as the
6610i's [C:run], since the model plays neither phone's own output stage.

The ringing tones are made on the main processor ([the main processor's sound](#the-main-processors-sound)). The volume
is the power chip's output amplifier (`AudioCtrlR` bits 3–0: 6, 9, C, E and F for volumes 5 to 1), which the model does
not follow yet, on this phone or any other [C:run].

## The 1100

The 1100 is the second Series 30 phone on the UPP2M v1.0, after the 2300, and the first with a flashlight. Its board is
`rh18-0881`, the HWIDs 0881 and 0882 of the PWB 1aw_15, and its build 08.11. The addresses below are 08.11's.

08.11's image names no content type (no `application/` or `text/`), no Java platform (no MIDP, CLDC or MIDlet), no
browser (no WAP, WML or HTML) and no OBEX. A multimedia message's arrival is a line of its trace alone (`MMS
notification received`) [C:fw]. Its flash holds the software and the store of records, and no file system [C:run].

Of the DCT-4 landmark set, five of six resolve: `cp15_veneer`, a stub that drains the write buffer, is in none of the
Series 30 builds read (the 2300's and the 1100's 08.11, the 1600's 07.02) [C:fw]. The two the emulator intercepts,
`assert_fail` and `hw_reset_generate`, resolve.

### Its package

The package has the 2300's form: a main image and 30 language packs, no content, and `FactorySetLevel=0` [C]. Its 231
product codes each name a pack by two letters [C]. The factory lays the image and one pack and sends the full factory
set, as for the 2300.

### The 1100's keys

The 1100's keys are the 2300's lines without left (GenIO 28) and right (P1.2): sixteen keys of their own lines and the
power key [C:doc: the engine chapter's table of the keys; C:run].

### The 1100's buzzer

The ringing tones are the buzzer's, on the UEMK's buzzer driver [C:doc: the engine chapter p.21]. 08.11 sets each
note's pitch in `BuzzFreqR` and its loudness in `BPWMR`, `0x40` with a duty of 63 in bits 5:0, the duty a little
different from note to note [C:run]. The ringing volume's five levels write duties of 2 to 3, 3 to 4, 4 to 7, 6 to 9
and 6 to 9 again: level 5 drives the buzzer as level 4 does, in the list's preview and when a call rings [C:run]. The
8310's 06.20 rings at its own default with duties of 5 to 8, and the two sound about as loud on the model (peaks of
4,616 and 4,802 of 32,767) [C:run]. Nothing of the 1100's buzzer's sound is known: the model gives it the 8310's
curves and level (`BUZZER_5140287`) [S].

### The 1100's lights

Two yellow-green LEDs light the display and the keys, on DLIGHT, and 08.11 writes its level as the 2300's does [C:doc:
the engine chapter p.24; C:run]. Its display module (4850341) has its own part, `S6B0727_YELLOW_GREEN`: the 2300's
controller and glass, as a real 1100's idle screen fills its window as the 2300's does [S], lit in the hue Nokia's
guide for Taiwan draws its screen in, at the 2300 glass's lit lightness [S]. The flashlight is a white LED (V321) on
the UEMK's KLIGHT [C:doc: the schematics p.4].
08.11 lights it by the output's level alone: Menu > Extras > Flashlight > On writes `DriverPWMR` `0x00FF`, reads two of
the A/D's channels, then writes `0x001F`, and `DriverR` stays 0 throughout [C:run]. Nokia gives the LED's current as
20 mA at 25 °C and 6 mA at 85 °C [C:doc: the engine chapter p.21], and the level is how 08.11 holds it, at
`0x010DB276` [C:fw]. It reads the battery's voltage `V` (channel 12) and temperature `T` (channel 1), takes a target
current `I = min(26.25 - 0.25 T, 20)` mA, the LED's drop `Vf = 3.4 - 0.0045833 T` volts and `X = 0.95 × 10 × I /
1000` volts, and sets the duty to `X / (V - Vf)`: 100 % where `V - Vf` is no more than `X`, and 0 from 85 °C. With the
10 as the LED's resistor in ohms [D], the mean current is 0.95 of the target whatever the battery's voltage, so the
torch's light is steady and the level only follows the battery. The board states it (`LightOutput::KlightLevel`): the
torch is lit at any level above 0. Each of the five ways the user guide gives lights it on the model: Menu > Extras >
Flashlight > On, C pressed in standby (lit 1.5 s), a long press of C (lit while held), C pressed twice (lit until C
again), and in a call C for Options, then Flashlight on, the last of the call's options [C:run; W: the user guide
p.31]. While it is lit the screen's top line shows a small sun [C:run].
