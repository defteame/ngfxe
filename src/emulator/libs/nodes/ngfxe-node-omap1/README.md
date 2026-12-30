<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-node-omap1

The OMAP1 node: the composition of TI's application processors, being brought up. The first die is the OMAP1510, the
application engine of the 9500. Layer `nodes`, `no_std`.

It is a node that runs beside a step node (`NodeRun`), in master ticks. It builds the MPU's machine (`Omap1Builder`,
`Omap1Node`): the TI925T on its page MMU, the SDRAM, the internal SRAM and the DSP's memory as the MPU sees it, and the
chip's register blocks as TI's documents describe them. A block is a model of `ngfxe-ip-omap` or a catch-all that logs
its accesses (`map`, `catchall`). The clock manager's registers give every block its clock (`clocks`). The DSP runs
beside the MPU: the C55x core in its second revision, with TI's extensions for image and video (`ngfxe-ip-tiku`'s
`hwe`), on its own memories, blocks and management unit (`dsp`, `dsp_bus`, `dsp_run`); what its boot ROM leaves behind
stands in the ROM's place. With the switch `app-two-cores` it runs ahead on a processor core of its own, on a second
fabric with copies of the blocks it reaches (`beside`, `ahead`, `far`).

Of the board's parts the DiskOnChip, a memory card in its slot (`card`), the keys (`keys`), the displays (`screens`)
and, on I²C, the audio codec and the keyboard's controller answer. The codec and the amplifier behind it hang on the
serial ports too: what they play is the node's sound (`sound`). What software writes to UART3, the boards' debug port, is
the run's lines (`console`). The MPU enters where a boot device's first bytes decode, or where `Omap1Options::start`
says, with memory laid as a loader would leave it.

It stops in words where the node lacks what the software asks: at a reset of the chip or of the MPU.

Design: [the machine](../../../../../docs/architecture/machine.md#several-nodes).
