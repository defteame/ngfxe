<!-- SPDX-License-Identifier: MPL-2.0 -->

# The `tiku` family — the TIKU line

The DCT-4 phones on Nokia's TIKU and TIKUEDGE dies, and the chip as the 6230's images list it. Each product type's facts
are in its folder; the family's counts are in [the generation's table](README.md).

## 1. The product types

16 are GSM phones, 3 GSM and WCDMA (the 6650, the 6651 and the 7600) and 9 CDMA [D: `index.yaml`]. The census read
the whole DCT-4 library (`census:dct4`). The node is a TI925T MCU (ARMv4T with an MMU, little-endian) and two Lead3
DSPs, the A-DSP (sound, tones, music, video) and the C-DSP (the radio), both programs inside the MCU image; SDRAM on a
bus of its own, a NOR and a NAND behind an adapter on the memory interface. The dies, each a row of
[the overview's main ASICs](../OVERVIEW.md#main-asics-and-application-processors):

- TIKUEDGE v1.x (TIKUEDGE 1.1 and v1.11, code 4375107). The 6230's is TIKUEDGE v1.11, answering `0x1052` and marked
  TIKUEDGE 1.1: one ordered part printed both ways (its `silicon.main_asic`).
- TIKUEDGE v2.0, also printed TESP v2S.
- TIKU v1.2x, the WCDMA phones'.

Its PMIC is the UEMEK or the UEME (the 6230's a UEME v2.0 in TFBGA244, marked 4370945), with ZOCUS on the PMIC's CBUS
lines. Its RF ICs are the UPP line's Helgo. Its panels sit on TIKU's 8-bit parallel display port
(`display-dif-parallel`).

## 2. The chip, as its images list it

The images carry the chip's own tables beside the code that uses them [C:fw: `survey:tiku-6230`, the 6230's builds
03.14, 04.28, 04.44 and 05.50]. The counts below are the same on the four builds unless a row says otherwise.

### 2.1 The blocks

The register tool's table of blocks gives each block's **extent** (49 rows, the same on every build); the linker's
region table gives the bases the software is linked with (57 device rows up to 04.44, 52 from 05.24: the rows marked
† are on the 57-row table only). Names are the service software's and the system module's.

| Base | Block | Extent |
|---|---|---|
| `0x08000000`† | the memory controller | `0x60` |
| `0x0C200000`, `0x0C210000` | the API RAMs (the MDI's and the MADI's shared memory); `0x0C210FE0`† a row inside the second | — (region table only) |
| `0x0C300000`, `0x0C340000`† | RHEA bridge control, the C-DSP's and the A-DSP's | `0x0E` (the first; the second region table only) |
| `0x0C302000`, `0x0C342000` | LEAD3 MMI, both DSPs | `0x0E` each |
| `0x0C305000`, `…5100`, `…5200` | the DSP PLL, the MCU PLL, the accessory PLL | `0x28` each |
| `0x0C305400` | STI, the service trace port | `0x18` |
| `0x0C345400` | unnamed, the A-DSP page's twin of STI's place | `0x12` |
| `0x0C305500`, `0x0C345500` | DSPMIF, each DSP's start and hold (the die's id at `DMIFIDR`) | `0x08` each |
| `0x0C305600`, `…5700`; `0x0C345600`†, `…5700`† | DSPTIMER, DSPSIO, both DSPs | `0x06` each (the A-DSP's region table only) |
| `0x0C306000` | the pin functions (Toplevel) | `0x28` |
| `0x0C348000` | CTSI: interrupts, clocks, sleep, timers | `0x18E` |
| `0x0C348200` | PUP: the GenIO lines, the MBUS port | `0x50` |
| `0x0C348300` | CODER | `0x0C` |
| `0x0C348400` | UIF: the keyboard ports, the CBUS master | `0x5A` |
| `0x0C348500` | ACCIF: the FBUS port, infrared, the Bluetooth port | `0x8E` |
| `0x0C348600`, `…8700` | RXM, SCU | `0x16` each |
| `0x0C348800` | SIMIF | `0x16` |
| `0x0C348900` | MFI | `0x5C` |
| `0x0C348A00` | BIF | `0x02` |
| `0x0C349000` | unnamed | `0xC20` |
| `0x0C380000`, `0x0C390000` | the API control words | — (region table only) |
| `0x0C3A0000` | BRAIN: clocks, resets, routing | `0xE0` |
| `0x0C3A1000`, `0x0C3A2000` | the two interrupt controllers | `0x180` each |
| `0x0C3A3000` | SDMA, eight copy channels | `0x200` |
| `0x0C3C0000`–`…0080` | Timer0–Timer4 | `0x1C` each |
| `0x0C3C5000`, `…5020` | RTC0, RTC1 | `0x1C` each |
| `0x0C3C7000`, `…7020` | GPIO, two banks | `0x1C` each |
| `0x0C3C8000` | MMC, the card port | `0x28` |
| `0x0C3C9000` | IR4M | `0x3C` |
| `0x0C3CA000` | CCP, the camera port | `0x40` |
| `0x0C3CB000` | DIF, the display port | `0x0C` |
| `0x0C3CC000` | the USB device block | `0x100` |
| `0x0C3CD000` | GPRSCIP | `0x20` |
| `0x0C3CE000` | Kasumi | `0x370` |
| `0x0C3CF000`, `0x0C3D0000`, `0x0C3D1000` | SST, SSR, SFI | `0x24`, `0x28`, `0x28` |
| `0x0C3D2000` | I2C | `0x40` |

### 2.2 The interrupts, the timers, the pads

- **The interrupt banks**: 21, each three register addresses — nine of CTSI (from `0x0C3480B8`), then twelve of the two
  interrupt controllers (four from `0x0C3A2010`, six from `0x0C3A1010`, two from `0x0C3A2110`). **The sources**: 217
  (bank, bit) pairs, four of them repeated — CTSI's first two banks (15 and 16 sources) and six banks of the controller
  at `0x0C3A2000` (32, 32, 32, 26, 32, 32).
- **The timers**: Timer0–Timer3 at `0x0C3C0000`–`0x0C3C0060`, 24-bit counters at 20.5833 (MHz); Timer4 at
  `0x0C3C0080` up to 04.44; RTC0 and RTC1 at `0x0C3C5000` and `0x0C3C5020`, 32-bit at 32.768 (kHz).
- **The early pad settings**: 24 stores on 05.50 (13 to the pin functions, 6 to PUP, 5 to UIF), 21 before.

### 2.3 The pins

**The firmware's pin table**: 110 lines the software drives by number, each with its port's registers and its bit:

| Pins | Port | Its registers |
|---|---|---|
| 0–15 | GenIO 0–15 (PUP) | `0x0C348202`, `…204`, `…20A`, `…20E`, `…212` |
| 16–31 | GenIO 16–31 (PUP) | `0x0C348206`, `…208`, `…20C`, `…210`, `…214` |
| 32–33 | GenIO 32–33 (PUP) | `0x0C34822C`–`…232` |
| 34–39, 40–45 | UIF's two keyboard ports, bits 8–13 | `0x0C348400`–`…40A`, `0x0C34840C`–`…416` |
| 46–77 | GPIO 0–31 | `0x0C3C700C`, `…7010`, `…7004`, `…7014`, `…7018` |
| 78–109 | GPIO 32–63 | `0x0C3C702C`, `…7030`, `…7024`, `…7034`, `…7038` |

**The 6230's board** (`RH-12`) wires them so [C:fw: `doc:rh12/L3 L4 Issue 1 2004-02 RH-12 RH-28/08-rh12-schem`
p. 31 and 37, and the sheets each row's part has]:

| Lines | Carry | Lines | Carry |
|---|---|---|---|
| GENIO0, 29 | audio clock, right ear data, to the UEME | GPIO0, 1 | infrared receive, transmit |
| GENIO1, 7 | build-of-materials straps | GPIO2–5, 8–12 | key columns, key rows (20 keys) |
| GENIO2, 5, 6 | TX controls, the radio chip's reset | GPIO6, 7, 13 | up, down, select |
| GENIO3 | the power amplifier's mode ("Edge Mode") | GPIO15–19 | card clock, data, command, data direction, command direction |
| GENIO4 | display reset | GPIO21 | display tearing line |
| GENIO8 | the FM tuner's 32.768 kHz reference | GPIO22, 24, 25, 40 | tuner write enable, clock, data, bus enable |
| GENIO12, 13, 15, 16, 20–22 | Bluetooth host wake, wake, reset, CTS, receive, transmit, RTS | GPIO23 | card supply enable (no card-detect line) |
| GENIO14, 18, 19 | USB transceiver mode, pull-up enable, suspend | GPIO26–29 | Bluetooth PCM clock, out, in, sync |
| GENIO17 | flash VPP enable | GPIO35, 36, 38, 39 | the functional cover's lines (not fitted) |
| GENIO23 | infrared shutdown | GPIO34, 51–60 | tied to ground |
| GENIO24–27 | camera clock, I2C clock, I2C data, shutdown | | |
| GENIO28 | the NAND adapter's interrupt | | |
| GENIO30 | loudspeaker amplifier shutdown | | |

### 2.4 The power chip's slots, the flash parts

- **The UEME's access layer**: every power-chip register the software names is a slot, mapped to a CBUS device (1, or
  2 from a split slot), an address, a width (8 or 16 bits) and how it is reached (read-only, read from a RAM shadow,
  read and written, written without a read first). 05.50: 66 slots, 58 with a register (40 on device 1, 18 on device
  2), device 2 from slot `0x30`; up to 04.44: 56 slots, 55 with a register, device 2 from slot `0x25`.
- **The flash parts**: the start-up identifies the NOR and looks its ids up in a table of its own — on no match, a trap
  and a reset. 10 rows on 05.50 (`0001:007E` twice, `0089:8876`, `00EC:22F0` twice, `00EC:22F8` three times, `00EC:22E8`
  twice, told apart by an extended id), 8 up to 04.44 (no `22E8`); each with the memory controller's flash word, the
  DSP PLL's pair 19/2 (up to 04.44 also the MCU PLL's, 19/3) and a byte for the trace port.
- **The two DSP programs**: the A-DSP's at `0x800000` (640 KiB), the C-DSP's at `0x8A0000` (384 KiB from 04.28 on,
  ending at `0x900000`, where a second region of MCU code begins); each DSP is handed a vector page, a boot block and a
  descriptor by the MCU, and its own loaders copy the rest word for word — nothing in them is packed.
