<!-- SPDX-License-Identifier: MPL-2.0 -->

# The `wd2` family

The `wd2` family covers the DCT-4 phones on Nokia's UPP_WD2 dies: the first Series 60 phones. One ARM9 runs Symbian OS
and the cellular software together, and one Lead3 DSP works beside it. This page is for whoever works on the family:
what ngfxe builds of it, what each stage of the first phone's boot needs, and the phones it registers.

What each of its phones costs to emulate is [hardware coverage](../hardware-coverage.md). What its first phone does not
do yet is in [the known limitations](../../reference/known-limitations.md#the-nokia-7610).

## What ngfxe builds of the family

The family is being brought up. Its code:

- its products crate `ngfxe-products-wd2`, with the 7610's first board and build 4.0421.4 and the 6600's HWID 8414
  with build 5.53.0, both in `Bringup`
- its node crate `ngfxe-node-wd2`;
- its block crate `ngfxe-ip-wd2`, which TIKU's node uses too, beside the UPP's blocks in `ngfxe-ip-upp`;
- the factory's procedure `dct4-wd2`;
- the assembly's feature `wd2`, which no default bundle turns on;
- the feature `wd2` of the apps' crates: the shell reads a die, the browser has the family's two modules and the
  desktop app has it when built with `--features wd2`.

The node runs both phones' own firmware to S60's idle screen and its main menu, with a SIM card in the phone and the DSP
on its own code. On the built-in network the phone registers, and a call connects and holds
([the node's README](../../../src/emulator/libs/nodes/ngfxe-node-wd2/README.md)).

### The apps

In the apps the family's two phones are offered apart, marked *Early*, as the 6230 is. The browser loads the family's
own two modules, `ngfxe_web_machine_wd2` and `ngfxe_web_factory_wd2`, only on a page that offers the family (the flag
`models.early`) and holds or makes one of its phones. The desktop app has it when built with `--features wd2`
([the apps](../apps.md#the-web-app)).

The DSP can have a processor core of its own: a second worker on a page that can share memory, a thread on the
desktop. The node's switch `two-cores` turns that on: off as built, on in the apps
([a processor that runs ahead](../machine.md#the-rule)).

A die is one file: its board's boot slot, the NOR dies end to end (the 7610's 40 MiB, the 6600's 32). A page without
the family's modules tells the two apart by that length. The factory lays a die from the installer and boots it for
its factory state, its first boot and its first start; `ngfxe factory publish` publishes it, its stamp naming what the
lay leaves out, so a hosted pre-built image can be offered.

## The chip

The die puts two halves on one bus. Its 2G body is the UPP's: the UPP8M's blocks, each `0x06140000` higher. Its PDA
half has TIKU's blocks at places of their own. A block is named after the UPP's or TIKU's block it matches, unless
WD2's own code or documents name it. The node's block table
([`map`](../../../src/emulator/libs/nodes/ngfxe-node-wd2/src/map.rs)) has every row with its evidence.

| Where | What |
|---|---|
| `0x00000000`, `0x02000000`, `0x04000000` | NOR on chip selects 0 to 2. The 7610's C: drive occupies the third die. The 6600's shares the second die with its extension ROM. |
| `0x06000000` | the 7610's USB controller or the 6600's fourth NOR die |
| `0x08000000` | the memory controller, TIKU's |
| `0x0A000000` | the SDRAM |
| `0x0C000000`, `0x0C004000` | the on-chip ROM and RAM |
| `0x0C030000` | the DSP's large RAM |
| `0x0C100000`, `0x0C110000` | the mailbox to the DSP and its doorbell |
| `0x0C120000`–`0x0C121FFF` | the PDA half: the system controller, the two interrupt controllers, the DMA, the card port, six timers, the GPIO, the camera and display ports |
| `0x0C140000`–`0x0C14FFFF` | the DSP's side: its memory interface, the three PLLs, the trace port, the pin functions |
| `0x0C150000`–`0x0C150B11` | the 2G body: CTSI, PUP, UIF, ACCIF, SIMIF and the DSP's radio blocks |
| `0x0D000000` | the trace window |

### Two systems on one processor

Symbian's kernel and the cellular software share the ARM9. The kernel takes the PDA half's interrupts. The cellular
software is an extension of it, with its own tasks, and takes the 2G body's, which the CTSI passes on as two of the
interrupt controllers' sources. Each prints its messages through a port of the trace window, and a run shows both as
its `OSMO` lines.

### Sleep and the MBUS

The cellular software ends its idle routine in one of two sleeps, a store to the system controller that stops the MCU
until an interrupt comes. In the deeper one the kernel's tick is off and Timer5 counts the time slept, which is added to
the phone's clock at the wake. While the DSP is held too, the machine goes over the steps of a sleep in one.

Once the first start's questions are answered the phone broadcasts one frame on its MBUS, and allows no sleep until the
frame is out [C:fw]. The bus is [the UPP's](upp.md#mbus-and-the-fbus-cable), with nothing on it: the frame goes out, no
answer comes, and none is sent again [C:run: the 7610, ten minutes at the idle screen].

### Off, on again, and a restart

The phone switches itself off through its power chip, by 0 to the chip's watchdog. The chip then holds the reset line
PURX and drops every supply but its clock's: the memory is lost, the clock runs on. The power key, a charger or the
clock's alarm starts it again. 240.5 ms later PURX is released and the boot looks for the reason, in this order
[C:fw: both phones' boot, `0x36C0`-`0x3A6C`]:

- bits 1 to 3 of `CTSIARR`: the chip was reset, so the start goes on;
- about a second after PURX, the power key still held;
- the power chip's events of the clock's alarm and of a charger, read through the mask the boot opens for them.

With none of them it switches the phone off again, so a tap of the power key starts nothing.

An alarm for the same day goes into the clock's alarm as soon as it is set, if it is more than two seconds ahead. One
for a later day leaves the clock's alarm at midnight, when the software looks again. At the first full minute after its
time was set the software loads the power chip's clock once more, through the registers that hold the alarm too, and
writes the alarm back two of the chip's seconds later. A phone switched off in between keeps the time loaded as its
alarm: the one that was set doesn't start it [C:fw: both phones, C:run].

At the same minute the software changes a note in its memory, and puts it right again some four seconds later. Its power
key doesn't wait for that. A phone switched off in between asks for the time and the date at its next start, whatever
the power chip holds: the memory of six moments around that minute was started with the chip of each, and the memory
alone decides [C:run: both phones].

A phone as Nokia made it asks for both at its first start, and *Auto time update* is Off. The factory's first start
answers them as they stand (09:00, 1 January 2004), and past that minute sets *Auto time update* to On in the phone's
own menu, for which the phone restarts itself (`PackageRule::first_start`). A phone started from this memory asks
nothing, its chip's clock new, kept, ahead or behind, and shows the network's date and time at its first idle screen,
some 20 s after power-on [C:run: both phones].

It stores its clock as the network's time comes and once more at its first full minute after that. A phone cut off in
between the writes of one of them asks for both at its next start: the 7610 from 17.5 to 21 s after its start, not at 17
or 21.5 s [C:run]. The second falls within about a minute and a half of the start.

With no alarm set the software leaves the clock's alarm at midnight, to count the day. A phone that is off then is on
for 3.4 s, with no light, sound or picture, and switches itself off; the apps show it as running for that time [C:run:
both phones]. Its clock driver writes the power chip's day counter (`RTCDR`) back as it read it and waits until it reads
0 [C:fw: both phones], so any write must clear the counter, whatever is written. That is concluded from this wait: no
document says it.

The software restarts the phone by 4 or 8 to `CTSIARR`, which resets the chip alone. The power chip, the memory and what
is on the board beside the chip run on. The cellular software leaves its reason in on-chip RAM at `0x0C00428E`, one of
DCT-4's codes. A phone switched off with a charger in does so with `0x0C` and comes up charging, as one does where a
charger goes in while it is off. The power key then starts it whole [C:run: both phones].

The node goes through the machine's own calls for all of this, as the other families' do, so the apps need nothing of
their own. `ngfxe-node-wd2`'s `fabric/reset.rs` lists what each keeps.

### Nokia's two digests

The boot code checks two MD5 digests before it starts the kernel: the core's ROM and the variant's extension ROM. A
die whose digests do not match stays in the boot. So the lay itself is tested by both.

## The boot, stage by stage

The 7610's boot passes these stages, each a state the emulator must reach:

- B2: the boot code runs;
- B3: the MMU on, the two digests checked;
- B4: the kernel's first thread switch, the cellular software's tasks;
- B8: the DSP at its idle;
- F: the factory state, then the first start, which formats the C: drive;
- B5: the power-up self-tests passing on their own;
- B6: the display;
- B7: the idle screen;
- B9: a camp and a call;
- B10: a tone;
- B11: an application installed;
- B12: the browser and the camera.

The table lists them in the order a bring-up needs them, with what must work first.

| Stage | Needs working first |
|---|---|
| B2 | the TI915T; the memory controller, the NOR's reads, the SDRAM and the on-chip RAM; the PLLs and the die's id |
| B3 | the MMU with second-level tables and the vectors at the top of memory |
| B4 | the interrupt controllers and the timers; the CTSI, UIF with the CBUS master, the power chip and the current gauge; the accessory interface; stand-ins for the on-chip ROM's routines |
| B8 | the Lead3 on its own code, with its memories, the mailbox and its interrupts |
| F | the FBUS cable on the test pads; the NOR's erase and program, the third die's eight small blocks at its top |
| B5 | the self-tests' loops: the pin functions, PUP, the power chip's loops, the backup cell |
| B6 | the DMA, the display port and the panel |
| B7 | the keypad and the five-way key; the Bluetooth port; the radio's receive side, which the cellular software's scan waits for; the SIM card |
| B9 | a network on the air; the sequencers' entry points, the frames the DSP queues for the radio chip; the burst coder's fire code |
| B10 | the codec's sound to the host, the amplifier's enable |
| B11 | the card port and the card, Bluetooth with a peer, the USB controller |
| B12 | the camera port and its sensor |

## The phones registered

The products crate registers two boards with the UPP_WD2 v3.2E die. The 6600 uses four 8 MiB flash dies and
runs its MCU at 104 MHz. The 7610 uses two 16 MiB dies and one 8 MiB die, with a 123.5 MHz MCU. Each board's
system timers count at a quarter of the MCU rate \[D: both kernels' tick periods at their programmed rates\].
The 6600's global core and its Euro-A variant, each from a package of its own, are the test pair. A new phone
registers on the built-in network, shows its idle screen with the network's time and sleeps between the network's pages.

The 6600's Bluetooth module is not on the accessory interface's port as the 7610's is, but on the CBUS, with an
interrupt on GenIO 22: `ngfxe-part-wireless::lrb5`. Behind both is the same controller (`controller`). Without an answer
from the module the phone's Bluetooth software tries again without end and the phone hardly sleeps \[C:run\].

The assembly test `wd2_board` runs a synthetic ARM program on each board. It checks the power-key release,
timer reloads, display writes and the rocker input levels the MCU reads. The 7610 reads its rocker
on the PDA GPIO. The 6600 reads five GenIO lines and also uses the GPIO 23 low interrupt for Down
\[C:fw: the keyboard drivers of 4.0421.4 and 5.53.0\].

Their folders are in
[the product catalog](../../../src/product-catalog/data/dct4/README.md).

| Product | Its catalog folder |
|---|---|
| the 6600 `NHL-10` | [6600-nhl10](../../../src/product-catalog/data/dct4/6600-nhl10/facts.yaml) |
| the 7610 `RH-51` | [7610-rh51](../../../src/product-catalog/data/dct4/7610-rh51/facts.yaml) |
