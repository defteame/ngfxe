<!-- SPDX-License-Identifier: MPL-2.0 -->

# The `tiku` family

The `tiku` family covers the DCT-4 phones on Nokia's TIKU and TIKUEDGE dies. This page is for whoever works on the
family: what ngfxe builds of it, what each stage of the first phone's boot needs, and the phones it registers.

The family's facts (its dies, the chip's own tables as the images list them) are
[the product catalog's page](../../../src/product-catalog/data/dct4/family-tiku.md). What each of its phones costs to
emulate is [hardware coverage](../hardware-coverage.md).

## What ngfxe builds of the family

The family is being brought up. Its code:

- its products crate `ngfxe-products-tiku` (the 6230, `RH-12`, with three boards and the library's eleven builds, each
  `Bringup`);
- its node crate `ngfxe-node-tiku`;
- its block crates `ngfxe-ip-tiku` and `ngfxe-ip-wd2`, and `ngfxe-ip-omap`, whose USB controller is on its die;
- the assembly's feature `tiku`, which no default bundle turns on.

The node runs the 6230's firmware to its idle screen, with both DSPs running their own code. The phone plays tones,
camps on the virtual network, makes calls, sends and receives messages and browses over GPRS. You can install and read
content over the cable or by infrared. The phone also takes a memory card, and gives a PC on its USB cable its modem,
its files and Nokia's own services. See
[the node's README](../../../src/emulator/libs/nodes/ngfxe-node-tiku/README.md).

A phone after the 6230 is data where its die, its parts and its lay procedure are the 6230's.

### The apps

In the apps the family is offered apart, marked *Early*. The browser loads the family's own two modules,
`ngfxe_web_machine_tiku` and `ngfxe_web_factory_tiku`. It loads them only on a page that offers the family (the flag
`models.early`) and holds or makes one of its phones. The desktop app has it when built with `--features tiku`
([the apps](../apps.md#the-web-app)).

Both build a phone's image from a person's own package by its first boot. Both keep the NAND beside the NOR, the
image's and each phone's.

## The boot, stage by stage

The 6230's boot passes these stages, each a state the emulator must reach:

- B2: the first device access;
- B3: the MMU on;
- B4: the scheduler up;
- B5: the power-up self-tests passing on their own;
- B6: the display initialised;
- B7: the idle screen;
- B8: both DSPs at their idle;
- B9: a camp and a call;
- B10: a tone;
- F: the factory's first boot (the NAND formatted, the content pack unpacked);
- B11: an application installed;
- B12: the browser and the camera.

The table lists them in the order a bring-up needs them. Each row has what must work first, and its evidence. Until
its row, a block is a store or a stub that refuses. The evidence:

- *img*: the image's own code and tables;
- *doc*: Nokia's documents;
- *pub*: a public manual;
- *sib*: a model the UPP line already has.

| Stage | Needs working first | Evidence |
|---|---|---|
| B2 | the TI925T, little-endian, with its coprocessor operations; the bus's little-endian view and the DSPs' windows; entry at the header's entry word and the on-chip ROM's two services; CTSI with nine banks; the NOR's reads, the SDRAM, the on-chip RAM; the image's tables read | pub, img, sib |
| B3 | the MMU: sections, access bits, single-entry invalidation | pub, img |
| B4 | the interrupt controllers, the timers and the 32 kHz clocks; PUP, UIF with CBUS, SIMIF; for their start-up handshakes the PLLs and STI, BRAIN, DSPMIF with the die's id, the NOR's identity (the flash-part table), the UEME's two register banks (the power-up reason reads a normal battery), the radio chip and the SIM; the board, the builds and their variants as data | img, sib, doc |
| B8 | the two DSPs on their own code; DSPMIF, the PLLs, STI and BRAIN working; the radio DSP's blocks and the channel between the DSPs as stores | img, sib |
| B5 | for the self-tests: ACCIF, the pin functions, GPIO, the camera port, the NAND adapter, the keys (the matrix and the three lines), the FM tuner on pins | img, doc, sib |
| B6 | SDMA, the display port, the panel's controller (Sharp's or Seiko's) | img |
| B7 | the idle gate; the API RAMs with the MDI; the pin functions, GPIO, the UEME and the keys working | img, sib, doc |
| B9 | the radio DSP's blocks, the channel between the DSPs, the radio chip, the network outside the node | img, sib |
| B10 | the codec's sound to the host, the amplifier's enable | img, sib |
| F | the lay with the packages' files; ACCIF; the NOR's erase and program; the NAND adapter; the paged store, NAND and FAT images | img, doc |
| B11 | the card port and the card, the USB device block, Bluetooth with a peer, infrared | img, pub |
| B12 | the camera port and its sensor; the DSPs' video helpers | img, pub |

### The radio

The 6230's radio chip is the 6220's part, HELGO73A. Its chain hands the C-DSP each sample 66 quarter bits after its
instant on the air [S, fitted to the centre]. The DSP sets its frame from the FCCH by when the samples reach it
(`CTSIFTC` loaded with `0x248` at each block of 8 bits), opens a window for the SCH at quarter bit 4,719, and then
corrects its frame once by where the burst stood in it (`CTSIFTCLR`). It corrects by up to 56 quarter bits either way
[C:run], and past that it does not read the burst.

A delay in the chain comes off that correction. The corrections with the delay added back lie from 22 to 106 quarter
bits over 360 starts, in steps of 4, and 66 is their middle within a step. Without the delay the first window ended
before the burst did in about two starts of five. The phone tried again with the failed try's leftover correction, up to
sixteen times, and then began a new search after a pause of its own, so now and then it took 20 to 80 seconds to find
the network. No document gives the chain's latency.

## The phones registered

The products crate registers the 6230. The 6230b, its North American variant on a second bill of materials of the same
board, has a catalog folder and is not registered.

| Product | Its catalog folder |
|---|---|
| the 6230 `RH-12` | [6230-rh12](../../../src/product-catalog/data/dct4/6230-rh12/facts.yaml) |
| the 6230b `RH-28` | [6230b-rh28](../../../src/product-catalog/data/dct4/6230b-rh28/facts.yaml) |
