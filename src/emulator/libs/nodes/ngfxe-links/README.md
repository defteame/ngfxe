<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-links

The links between the nodes of a machine, by mechanism: a UART's characters and flow-control lines, a net's levels, a
PCM link's words, an analogue line's sound. Layer `nodes`, `no_std`. A link's kind is its mechanism and the board's
name for it a field: the 9500's XBUS is a UART link named `XBUS`, its XABUS a PCM link, its delayed PURX a net.

- `BoardLinks`: a board's links as the machine runs them (`ngfxe_emu_core::Links`). Each port feeds one wire, one
  direction of one link; an item arrives at the far end its latency after it was sent, and what is in flight is saved
  in the link's section, `link.<id>`.
- `LinkSpec`: a link as the board declares it, each latency with its basis (`Latency`). No latency is below two master
  ticks, and a modelled one says so (`[S]`).
- An analogue line carries one way what stands on it, a word at each change: the sound's name, not its samples. Its
  section is optional: without it nothing is on its way.
- A UART link checks each character against the receiver's character time and refuses one faster than it is declared
  for.

Design: [the machine's nodes and links](../../../../../docs/architecture/machine.md#nodes-agents-and-links).
