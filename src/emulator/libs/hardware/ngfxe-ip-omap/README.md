<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-ip-omap

TI's OMAP blocks on the phones' dies, a module per block. Layer `models-ip`, `no_std`; the TIKU node
(`ngfxe-node-tiku`) places them beside Nokia's own blocks.

- `w2fc`: the USB function controller, a full-speed device: its registers, the control endpoint and fifteen others each
  way with their FIFOs, the standard requests it answers itself, its DMA requests and its interrupt line. The bus is
  `ngfxe-usb`'s; the PC's port at the cable's other end is `ngfxe-part-usb`'s.
