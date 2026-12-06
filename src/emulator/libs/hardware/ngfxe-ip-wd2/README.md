<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-ip-wd2

The blocks of Nokia's PDA-class dies, first met on WD2 and on TIKU's die. Layer `models-ip`, `no_std`; the TIKU node
(`ngfxe-node-tiku`) places them.

- `brain`: the system controller (clocks, resets, routing); not the UPP8M's BRAIN.
- `icv`: the IRQ and FIQ interrupt controllers, one model.
- `sdma`: the system DMA, a store; the node moves a started transfer.
- `timer`, `rtc`: the five general timers and the two RTCs, one counter timed exactly from its clock.
- `gpio`: the two banks of pins.
- `mmc`: the card port, an empty slot.
- `ccp`: the camera port, as far as the camera task's start.
- `dif`: the display port, which hands its FIFO's words to the panel.
