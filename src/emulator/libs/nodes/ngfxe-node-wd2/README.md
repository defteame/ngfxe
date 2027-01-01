<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-node-wd2

The WD2 node: the SoC composition of Nokia's UPP_WD2 dies, an ARM9 (TI's TI915T on v3.2E, read on a unit) and one
Lead3 DSP, with the UPP's 2G body and DSP-side blocks at new bases beside the PDA generation's blocks. Layer `nodes`,
`no_std`; the assembly links it under its feature `node-wd2` (in the `wd2` family's bundle, not in a default build).

It runs the Nokia 7610 and the Nokia 6600. It builds the MCU side's machine (`Wd2Builder`, `Wd2Node`) as far as the
firmware reaches from reset: the TI915T with the die's identity and its two-level MMU, the NOR banks as dies of
`ngfxe-part-mem`'s model, the SDRAM and the on-chip RAM, the blocks the boot and the kernel's start reach as models
(`answer`: TIKU's memory controller, the UPP's three PLLs, DSPMIF, UIF with the power chip and the board's current
gauge on its CBUS in WD2's form, the 2G body's CTSI cascaded into WD2's interrupt controllers, its accessory interface,
its SIM UART (SIMIF) and its GenIO pins (PUP), TESTIF in WD2's revision, the UPP's STI window, LEAD3MMI's latches, the
DSP's large RAM and the API RAM as stores in the DSP's order, the display port with either board's panel
(`ngfxe-part-display`'s DCS controller with 16-bit addresses, 176 × 208) and TIKU's DMA, whose display transfer moves
at once and raises its channel's completion, the PDA GPIO as one bank of TIKU's, WD2's own system controller, interrupt
controllers and timers), the trace window as the UPP boards' OSMO part at this die's base, the ISA tap at the two
entries the session resolves from the image's tables (the kernel's debug text and the cellular software's messages are
the run's `OSMO` lines), the on-chip ROM read as a unit reads it with the entries the cellular software reaches as
declared stand-ins (`rom`), and every other row of the die's SoC table as a catch-all that logs its accesses
(`catchall`).

In LLE mode (the feature `dsp-lle`) the DSP is a Lead3 core over its own views of the node's stores (`dsp_views`,
`dsp_bus`, `dsp`), the phone's SDRAM among them, where its software lays the sounds it plays. It is released by the
cellular software's DSP start and held by the rings' gate until its MDI reset. The UPP's MFI and SCU and the megacell's
RHEA bridge are on its side, the MFI's paths and FSMs run as the UPP's (`radio`): with a cell on the air its receiver
hears the built-in network, which hears the phone; with none it hears the noise floor. The UPP's codec interface
carries its sound to the mixer (`codec`), the node's one sound stream. With the feature `xlat-native`, or `xlat-wasm`
in the browser, its code can run translated (`dsp_xlat`, the speed switch `dsp-xlat`). With the switch `two-cores` it
runs ahead on a processor core of its own, in a second node over copies of the blocks it reaches (`beside` the
machine's side, `second` the DSP's, `wire` what crosses between two modules). Without `dsp-lle` the DSP is held.

The boot runs on at virtual addresses once it turns the MMU on, through its power-on check and its ROM digests to its
hand-off. The kernel's start runs on into its variant and its extensions, and in LLE mode Symbian OS goes on to start
S60. It stops in words where the node lacks what the firmware asks: at a CBUS transfer to a device the board fits no
part at, or at a call into the on-chip ROM no stand-in answers.

The phone switches itself off through its power chip and on again by the power key, a charger or the clock's alarm, and
its software resets the chip by a store to `CTSIARR` (`fabric/reset`, which lists what each keeps). Both go through the
machine's own interface (`power_mode`, `power_wake`, `off_tick`, `power_off`, `sw_reset`), as on the other families.

The panel's glass is the node's display. The power chip drives the display lights while DLIGHT is low and the
keypad lights while CALLED1 is high (`outputs`). Both keypads use six UIF rows and a sixth column on a PDA
GPIO line. The 7610's five-way key uses PDA GPIO inputs. The 6600's rocker uses GenIO inputs and a separate
GPIO interrupt on Down. The power key goes to the power chip on both boards (`keys`).
A charger, a headset with its button and the SIM card are put in and pulled out while it runs (`plugs`), each an input
of the power chip at the board's levels, and the front panel answers them with the rails, the vibra and the battery's
voltage. The battery (`battery`) is full for good, or a cell that starts at a chosen charge (`--battery`), drains while
the phone is on and fills from the charger; the phone's bars, its warnings, its switching off and its charging follow.
Its accessory interface's F-UART is the FBUS cable's host port (`fbus`, on the board's test pads), so `--fbus-send`,
`--fbus-tcp` and the factory's steps reach the cellular software's servers.
The power chip's clock starts from what a kept phone's last session left of it (`--rtc`) and is handed back at the end.
The SIM card in its holder (`sim`; `--sim`: the built-in test card, one with a PIN, or none) talks to the cellular
software through the UPP's SIM UART, its clock from the CTSI, its supply and its card-detect input at the power chip.
The camera module (`camera`) is the 7610's M-X or the 6600's TCM8100MD. Each answers its driver on two GenIO
lines. A PDA GPIO line enables the module. Pictures come in at the camera port (`ngfxe-ip-wd2`'s `ccp`)
and go to memory through DMA at each picture's end. A longer exposure, the phones' night mode, makes a dark scene
brighter and its pictures slower.

The cellular software's power-up self-tests close their loops through the UPP's self-test wiring (`ngfxe-ip-upp`'s
`stwire`), made from the board's nets to the UEME, the die's connection-test lines and the UEME's loops: TESTIF (WD2's
revision of the UPP's, its lines at `+0x1A` and `+0x1C`) switches the UPP's PUP's GenIO pins to the loops, and the
backup cell's bits are the board's.

Beside the machine it holds the board's facts the assembly asks (`board_facts`: the NOR banks and the SDRAM), the boot
medium's slot (`wd2.nor`, the banks end to end in base order), the die's SoC table (`map`: every block of the boot
code's memory map with its evidence), its knobs (`Wd2Options`) and what it models as tables (`capabilities`).

Design: [the machine](../../../../../docs/architecture/machine.md) and its
[WD2 node's numbers](../../../../../docs/architecture/machine.md#the-wd2-nodes-numbers).
