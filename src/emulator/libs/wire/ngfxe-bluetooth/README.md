<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-bluetooth

What a phone's Bluetooth controller and the device at the other end share. Layer `wire`, `no_std`, no allocation.

- `hci`: the host controller interface's numbers: packet types, commands, events and error codes.
- `air`: the frames between two controllers, one format both ways: who is there, names, links, data, and the outcome of
  a pairing.

The phone's controller is `ngfxe-part-wireless`'s; the other device is `ngfxe-pc`'s.

## Sources

The Bluetooth SIG's published Core Specification 1.1 and 1.2 [C:doc]. The air's frames are ngfxe's own: they carry
what the radio's link managers settle between them, not the radio's packets.
