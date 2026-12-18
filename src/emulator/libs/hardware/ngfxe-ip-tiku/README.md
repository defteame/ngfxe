<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-ip-tiku

TIKU's own blocks, a module per block. Layer `models-ip`, `no_std`; the TIKU node (`ngfxe-node-tiku`) places them
beside the blocks of `ngfxe-ip-upp`, `ngfxe-ip-lead3` and `ngfxe-ip-wd2`.

- `tc`: the memory (traffic) controller, a store; its flash-to-SDRAM copy engine is refused.
- `funcif`: the pad functions, a latch per register, with the pins' control bits and function fields.
- `gprscip`: the GPRS cipher, a store.
- `unnamed_c349`: the unnamed block at `0x0C349000` beside the 2G body, a store.
- `xfer`: the A-DSP's transfer block at its ports `0x1800`–`0x184F`, four channels between its internal RAM and the rest
  of its data space; the node moves a started channel's words.
- `hwe`: the A-DSP's hardware extensions for image and video, the coprocessor its `copr()` instructions drive (TI's
  SPRU098): the DCT/IDCT, the motion estimation and the pixel interpolation. Their per-pixel sums are the patents' and
  H.263's; the transforms' fixed-point arithmetic, chosen to meet IEEE 1180, and the registers' timing, inferred from
  the A-DSP's routines, are not TI's, which were never published.
