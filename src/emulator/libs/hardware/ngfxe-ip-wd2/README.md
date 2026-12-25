<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-ip-wd2

The blocks of Nokia's PDA-class dies, first met on WD2 and on TIKU's die. Layer `models-ip`, `no_std`; the TIKU node
(`ngfxe-node-tiku`) and the WD2 node (`ngfxe-node-wd2`) place them.

- `brain`: the system controller (clocks, resets, routing); not the UPP8M's BRAIN.
- `icv`: the IRQ and FIQ interrupt controllers, one model.
- `sysicv`: WD2's IRQ and FIQ controllers in its system page, three banks each, whose `+0x14` names the pending source
  (the 7610's).
- `sdma`: the system DMA, a store; a node moves a started display transfer through its bus (`Transfer`).
- `sysctl`: WD2's system controller at BRAIN's place: its clock switch's rows and status, and the DMA's request select
  (the 7610's).
- `timer`, `rtc`: the five general timers and the two RTCs, one counter timed exactly from its clock.
- `systimer`: WD2's six timers in its system page, which reload from `PERIOD` and request at `STATE` (the 7610's).
- `gpio`: the two banks of pins.
- `mmc`: the card port, with a card in its slot or none.
- `ccp`: the camera port, as far as the camera task's start.
- `dif`: the display port, which hands its FIFO's words to the panel.
