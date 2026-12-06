<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-dsp

The MDI boundary, the MCU↔DSP mailbox as the UPP line has it: the contract of a timed model behind the mailbox
(`MailboxModel`), the ports it reaches the machine through (`DspPorts`), the models that need no DSP program (`NullDsp`,
`ReplayDsp`), the DSP slot a node holds (`DspSlot`) and `Shadow`'s comparator. Layer `dsp`, `no_std`. The HLE
(`ngfxe-dsp-hle-mdi`) implements the contract; what crosses the mailbox is `ngfxe-mdi`'s.

In LLE mode, the default, the DSP's own code runs on ngfxe's Lead3 core as the node's agent and implements none of
this: the MCU meets it through the hardware.

Design: [the MDI boundary](../../../../../docs/architecture/processors-and-dsp.md#the-mdi-boundary).
