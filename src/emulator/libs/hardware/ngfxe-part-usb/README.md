<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-usb

A phone's USB beside its main chip. Layer `models-part`, `no_std` with `alloc`; the WD2 node fits them where its
board has them (the 7610's).

- `isp1182`: the 7610's device controller, a Philips ISP1182 on the flash bus: two bytes of address space, an interrupt
  line, sixteen endpoints with their buffers. Its `isp1182` section.
- `port`: the PC's port at the far end of the cable. The PC's requests come in as `ngfxe-usb`'s frames; the port turns
  them into transactions with the phone's controller, whichever it is, at a full-speed bus's pace, and sends the results
  back. Its `usbport` section.

## Sources

The ISP1183's data sheet (Philips, rev. 01, 24 February 2004) [C:doc], whose commands are those the 7610's driver uses
[C:fw]; no sheet of the ISP1182 itself was found. The Universal Serial Bus Specification 2.0 [C:doc].
