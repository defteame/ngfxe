<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-node-tiku

The TIKU node: the SoC composition of Nokia's TIKU and TIKUEDGE dies, TI's TI925T and two Lead3 DSPs on one die, with
the 2G body's blocks beside the PDA generation's and TIKU's own. Layer `nodes`, `no_std`; the assembly links it under
its feature `node-tiku` (in the `tiku` family's bundle, not in a default build).

It runs the 6230's firmware to its idle screen: the power-up self-tests pass, and the panel, the keys and the SIM card
in the holder work. In a build with LLE mode both DSPs run their own code; without it both are held in reset, and the
firmware reaches its scheduler and resets itself at about 5.4 s of machine time, as neither DSP reports. The phone
plays its tunes and tones through the node's mixer, with no microphone, and talks over the FBUS cable (the 2G body's
UART). With LLE mode its radio runs on the network the builder is handed: the C-DSP's layer 1 drives the RF die through
SCU and hears the cell through MFI, and the phone camps, calls with the far end heard and sends and receives short
messages; packet data, infrared and the memory card are not modelled. Its rows in
[the known limitations](../../../../../docs/reference/known-limitations.md) are keyed `ngfxe-node-tiku::…`.

`TikuBuilder::build` builds the node (`TikuNode`, with the agents `mcu`, `cdsp` and `adsp`) from its knobs
(`TikuOptions`); `board_facts` is what the assembly reads of a board without building its node. The blocks come from
`ngfxe-ip-upp` (the 2G body), `ngfxe-ip-wd2` and `ngfxe-ip-tiku`; the parts are the shared `ngfxe-part-*` models and
the power chip.

Design: [the machine](../../../../../docs/architecture/machine.md) and its
[TIKU node's numbers](../../../../../docs/architecture/machine.md#the-tiku-nodes-numbers).
