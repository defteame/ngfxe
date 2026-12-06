<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-node-upp

The UPP node: one UPP8M phone, its SoC's blocks, companion and board parts composed statically, with nets, power, reset
and boot ROM. Layer `nodes`, `no_std`; the assembly builds it (feature `node-upp`) for every board of the UPP line.

## What it composes

`UppNode` is a `Node` and `StepNode`, run item by item through
[the step](../../../../../docs/architecture/machine.md#the-step), with a `match` on a `DevId` per access and no `dyn`.
It holds the ARM7TDMI (`ngfxe-cpu-arm`), every UPP block (`ngfxe-ip-upp`; unmodelled ones as counted, loud scratch
blocks), the UEM, the board's parts, the DSP behind the MDI, the mixer, the OSMO trace window and the boot ROM's service
table.

`UppBuilder` builds it from the board's facts, the network (`ngfxe-bts`'s `Network`, so the node names no network
crate), the laid media and the host's executors. `capabilities` lists what the crate models; the `upp` family's
`Capabilities` is held to it.

## The DSP

The slot (`DspSlot`, chosen by `UppOptions::dsp`) holds the HLE, nothing, a replay, the Lead3 (`Lle`) or the Lead3
shadowed by the HLE (`Shadow`); the catalogue sets each build's default. In LLE mode (feature `dsp-lle`) the Lead3 is
agent 1 beside the ARM, run in the step's item 16b, on the one fabric (`lle::one_fabric`: every store both masters reach
exists once), with the RHEA bus (DSP port `p` at MCU byte `0x06000000 + 2p` [D]), the blocks' DSP sides and the radio's
join to the network (`lle::air`). The translators are features: `xlat-native` and `xlat-wasm` for the DSP, and with them
the MCU's (`mcu-xlat-wasm` in the browser). See
[LLE and HLE](../../../../../docs/architecture/processors-and-dsp.md#lle-and-hle).

The UPP8M is the only line with two compositions, the stand-in's and the hardware's. They stay in this crate and
`ngfxe-ip-upp` (`check-compositions`): no other node, model or family copies them.

## Sections

Each model's section gets a local name, `[<agent>.]<leaf>[.<instance>][.<sub>]`, and the machine adds the node's id
([sections](../../../../../docs/architecture/machine.md#sections)). Every registered board has one node and keeps the
saved flat names (`sections`). `tests/sections.rs` holds the lists, and `tests/golden/schema/shapes.tsv` every
section's shape on every board.

## Tests

`tests/` checks the node on synthetic dies; `inspect` exposes its insides to tests, the lab and the bench. Firmware
boots, the golden runs, the audit and the A/B are in `ngfxe-tests`.

Design: [the machine](../../../../../docs/architecture/machine.md) and
[the UPP node's numbers](../../../../../docs/architecture/machine.md#the-upp-nodes-numbers).
