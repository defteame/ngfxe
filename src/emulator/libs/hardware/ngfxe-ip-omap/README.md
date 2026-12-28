<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-ip-omap

TI's OMAP blocks on the phones' dies, a module per block under the line that introduced it. Layer `models-ip`, `no_std`;
a node places them: the TIKU node (`ngfxe-node-tiku`) beside Nokia's own blocks, a node of an OMAP die as its own.

- `w2fc`: the USB function controller, a full-speed device: its registers, the control endpoint and fifteen others each
  way with their FIFOs, the standard requests it answers itself, its DMA requests and its interrupt line. The bus is
  `ngfxe-usb`'s; the PC's port at the cable's other end is `ngfxe-part-usb`'s.

`omap1` holds the OMAP1 generation's, the MPU's side, from TI's public manuals:

- `intc`: the two interrupt handlers, one model.
- `timer`, `timer32k`, `watchdog`: the MPU's three timers, the sleep clock's and the watchdog, over one down-counter
  (`down`).
- `rtc`: the real-time clock, on the sleep clock too.
- `clocks`: the clock manager and DPLL1; `ulpd`: the 48 MHz clock and the gauge of the sleep clock.
- `gpio`, `mpuio`: the pins, and the keyboard's rows and columns.
- `uart`: the three UARTs, one model.
- `dma`: the system DMA's nine channels and the display's, which moves its bursts through the node's bus.
- `uwire`, `i2c`: the two serial ports to the chips around.
- `mmc`: the memory card controller; what the card on its bus answers is the board's.
- `mailbox`: the four mailboxes to and from the DSP; `mcbsp`: the buffered serial ports.
- `dsp`: the blocks of the DSP's own I/O space (its interrupt interface, its timers, the registers its bridge, memory
  interface and cache keep) and its memory management unit, which the MPU programs.
- `lcd`: the display controller's timing; the picture is the DMA's.
- `latches`: the blocks that only keep what software writes.
