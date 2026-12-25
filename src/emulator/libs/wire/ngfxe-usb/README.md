<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-usb

What a phone's USB device controller and the PC at the cable's other end share. Layer `wire`, `no_std`, no allocation.

- `bus`: the bus as a device controller meets it (`Device`): a reset, frames, and the transactions of a full-speed
  device. Each controller's model answers it.
- `cable`: the frames that cross between the phone's end of the cable and the PC: whole requests one way (control, data
  out, data in), their results the other.

The controllers are `ngfxe-part-usb`'s; so is the port at the phone's end, which turns the PC's requests into
transactions. The PC is `ngfxe-pc`'s.

## Sources

The Universal Serial Bus Specification 2.0 [C:doc]. The cable's frames are ngfxe's own: they carry what a PC's driver asks
of its host controller, not the bus's packets.
