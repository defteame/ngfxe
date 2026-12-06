<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-bus

The emulation framework's bus: a node's memory stores, each master's view of them in its own byte order, the device
contracts, register tables, faults and write watches. Layer `emu-framework`, `no_std`.

- `bus`: one master's reads, writes and peeks, with the device bracket. `view`: a master's region table. `store`: the
  stores, arenas, dirty maps and watches.
- `order`: the big- and little-endian orders and crossed windows. `words`: a word-addressed master's view in bytes.
- `device`: the `Device` and `DeviceSet` contracts. `regfile`: register tables declared with `regs!`.
- `state`, `medium`: the `space` and `medium` snapshot sections.

Tests: the lane tables in both orders, crossed windows, two orders over one store, word views, geometries, arenas,
span reads, register tables and the device bracket, the address-space cases and the `space` section's round trip.

Design: [the machine's effects](../../../../../docs/architecture/machine.md#effects).
