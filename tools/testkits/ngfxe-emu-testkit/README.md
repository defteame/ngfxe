<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-testkit

The emulator's test support: the toy phone node (the template a node crate starts from), the run-ahead node on real
cores, the 9500-shaped toy pair, and the synthetic trial's program made in code. A `dev` crate, never shipped, kept apart from `ngfxe-testkit` so
that no tools crate can reach the emulator through its tests: the tools-track rule's allow-list leaves it out, and
`check-layers` refuses a tools crate that depends on it.

- `phone`: the toy phone node, with a SoC, time base, memory map, display, keys and sections of its own, none of them
  the UPP's. `ngfxe-emu-machine`'s `tests/toy_phone.rs` builds and runs it with no UPP code, seam by seam, so a test
  fails as soon as shared code starts assuming the UPP node.
- `run_ahead`: real cores, an ARM MCU and one or two Lead3 DSPs on one fabric, in a twin shape and a fast one, which
  `ngfxe-emu-machine`'s `tests/run_ahead.rs` holds to the contract for more than one DSP.
- `pair`: two toy nodes joined as the Nokia 9500's modem and application engine are, the modem the step node and the
  engine beside it, over the board's crossing nets (XBUS with its flow control, the wake lines, PURX, XABUS).
  `ngfxe-emu-machine`'s `tests/pair.rs` runs them as a joined machine: exact crossing times, flow control, the run's
  independence from its slicing, and the hand-off's cost.
- `synthetic`: the synthetic trial's program, 744 bytes made in code, which the session's tests and the trials open
  where no die is needed.

What a crate's own tests share without a machine stays beside that crate: the protocol's value generator in
`ngfxe-emu-proto` (feature `testing`), the die's DSP side on the core's bare bus in `ngfxe-c55x-kit`, the content the
install tests use in `ngfxe-content` (feature `fixture`).

The nodes follow [nodes, agents and links](../../../docs/architecture/machine.md#nodes-agents-and-links).
