<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-ip-lead3

The Lead3 megacell's own peripherals, TI's blocks inside the DSP subsystem. Layer `models-ip`, `no_std`; the UPP node
composes them in LLE mode only, the TIKU node on its die. Like every model they never see a descriptor
([the descriptor rule](../../../../../docs/architecture/overview.md#descriptor-rule)).

- `rhea`: the RHEA bridge and the idle configuration the core reads at `IDLE`; `rhea::tiku`, TIKU's revision.
- `pages`: the private I/O pages `0x0800`, `0x1800`, `0x2800` and `0x3800`, latched by port.
- `dma`: the DMA on page `0x1800`, four channels between the DSP's RAM and its data space.
- `api`, `dsptimer`, `dspsio`: TIKU's API control words, timer and serial port latches, one instance per DSP.
- `pcm`: the serial port with its frames running, a Bluetooth headset's voice on the 7610 and at TIKU's A-DSP.
- `latches`: the two-sided latch block the bridge, the timer and the serial port share.

Design: [the Lead3 DSP](../../../../../docs/architecture/processors-and-dsp.md#the-lead3-dsp).
