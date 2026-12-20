<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-ip-upp

The UPP's IP blocks and TIKU's revisions of them, one module per block, with the clock and LLE helpers they share.
Layer `models-ip`, `no_std`. The UPP node (`ngfxe-node-upp`) composes them; the TIKU node takes the blocks TIKU's die
shares with the UPP.

| Module | Block | Section, bytes |
|---|---|---|
| `ctsi` | the interrupt controller and MCU system timer | `upp.ctsi`, 483 |
| `pll` | MCUPLL, DSPPLL and ACCPLL, one model, three instances | `upp.pll.<NAME>`, 80 each |
| `sti`, `reset_latch`, `resetpath` | the window the reset routine polls, and the reset latch behind the CTSI | `upp.resetpath`, 127 |
| `testif`, `stwire` | the test interface and the self-test wiring its lines reach | `upp.stwire`, 44 |
| `uif` | two I/O ports with the keypad interrupt, the LCD's serial engine, the camera port; `uif::cbus`, the CBUS master to the UEM, in the UPP's form or WD2's | `upp.uif`, 329; `upp.cbus`, 182 |
| `brain` | BRAIN, the memory interface with its two DMA channels | `upp.brain`, 772 |
| `accif` | the accessory interface: the FBUS UART and the IrDA data path | `upp.accif`, 33,299 |
| `simif` | the SIM UART | `upp.simif`, 137 |
| `ebusc` | the external bus controller: the flash and RAM chip selects | `upp.ebusc`, 341 |
| `lead3mmi`, `dspmif` | the Lead3's memory interface and the MCU's side of the DSP's | `upp.lead3mmi`, 70; `upp.dspmif`, 81 |
| `pup` | the GenIO pin banks and the accessory line's engine (`pup::accline`) | `upp.pup`, 506 |
| `mdi` | the MCU↔DSP mailbox's RAM, interrupts and counters (the codec is `ngfxe-mdi`'s) | `mdi`, 104 |
| `clock` | the node tick the blocks count in | |
| `fixture` | the UPP node's wiring for the tests (feature `fixture`) | |

A DMA channel aimed at BRAIN's own window is refused; no firmware does it.

## LLE mode

The Lead3 reaches the UPP's blocks through the RHEA bus, DSP port `p` at MCU byte `0x06000000 + 2p` [D]. LLE mode
builds the blocks the DSP uses `with_lle`, and the DSP's accesses go through each block's DSP table; HLE mode keeps its
behaviour byte for byte (`tests/hle_pins.rs`). Each DSP side saves its own section in LLE mode only (`upp.ctsi.dsp`,
603 bytes; `upp.<block>.lle`).

- `lle`: what the DSP sides share, and the named latches. `ctsi::dsp`, `ctsi::tdma`: the CTSI's DSP half and its TDMA
  engine.
- `mfi`: the modem front end: the receive path, the RX and TX state machines [S], the transmit side.
- `coder`: the fire code's unit (3GPP TS 45.003 §4.1.2).
- `scu`, `rxm`, `cdma`: named latches.
- `mdi::sm`, `mdi::irq`: the MDI's state machines and interrupts.
- `uif::codec`: the codec interface.

## TIKU's revisions

The same blocks in TI's TIKU die (the 6230), its 2G body at `0x0C348000`, as Nokia's register tool lists them [C:fw].
TIKU's additions sit beside a block, never inside it: `ctsi::tiku` (nine MCU banks and the two DSPs' masks),
`sti::tiku`, `dspmif::tiku` (one interface per DSP, with its hold bits) and `uif::codec::tiku`.

| Section | Bytes | Holds |
|---|---|---|
| `<agent>.ctsi.tiku` | 466 | banks 8 and 9, the two DSPs' masks, 199 window slots |
| `<agent>.sti` | 58 | the 13 stores, the counts |
| `<agent>.resetlatch` | 73 | the request, the last event, the reason, the counters |

## WD2's revisions

The same blocks in Nokia's UPP_WD2 die (the 7610), its 2G body at `0x0C150000`. WD2's revisions sit beside a block
too: `uif::cbus`'s WD2 form, `dspmif::wd2` (the DSP's hold, read from the MCU's writes alone) and `testif::wd2` (a
wider window, its connection-test lines at `+0x1A` and `+0x1C`, which it copies into the UPP's latches the self-test
wiring reads).

| Section | Bytes | Holds |
|---|---|---|
| `wd2.dspmif.mcu` | 26 | the MCU's last `R2` write, its writes, releases and holds |
| `wd2.testif` | 30 | the fifteen latches |

The SIM chain (CBUS → UEM → SIMIF → card) is tested in `ngfxe-node-upp`: this crate may not depend on a part crate.
