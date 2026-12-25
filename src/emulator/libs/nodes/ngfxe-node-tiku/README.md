<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-node-tiku

The TIKU node: the SoC composition of Nokia's TIKU and TIKUEDGE dies, TI's TI925T and two Lead3 DSPs on one die, with
the 2G body's blocks beside the PDA generation's and TIKU's own. Layer `nodes`, `no_std`; the assembly links it under
its feature `node-tiku` (in the `tiku` family's bundle, not in a default build).

It runs the 6230's firmware to its idle screen: the power-up self-tests pass, and the panel, the keys and the SIM card
in the holder work. In a build with LLE mode both DSPs run their own code; without it both are held in reset, and the
firmware reaches its scheduler and resets itself at about 5.4 s of machine time, as neither DSP reports. The phone plays
its tunes and tones through the node's mixer and talks over the FBUS cable (the 2G body's UART) and infrared (its rings,
fed by the PDA generation's DMA). With LLE mode its radio runs on the network the builder is handed: the C-DSP's layer 1
drives the RF die through SCU and hears the cell through MFI, and the phone camps, calls with the far end heard, sends
and receives messages and has GPRS (the browser, multimedia messages, Java apps over the air, and the Media player's
streams from the operator's server, heard in real time); EDGE is not modelled.
The power chip's clock starts from what a kept phone's last session left of it (`--rtc`) and is handed back at the end;
its alarm switches the phone on. A reset the phone's software asks for keeps its cause, and the phone starts again.
Its battery is full for good, or a cell that starts at a chosen charge (`--battery`), drains while the phone is on and
fills from the charger (`battery`).
The charger, the headset with its button and the SIM card's holder are plugged in and out while it runs, the FM radio's
stations are heard with a headset in, its microphone is heard in calls, the camera's sensor sees the scene the host puts
before it, and a memory card is in its slot where the session lays one. Its Bluetooth chip, on the accessory block's
third port and five GenIO lines, starts and sleeps with the phone, which then reaches its deepest sleep; Bluetooth
switches on and off, with nobody around to find. A video recording runs to its end and is saved: the A-DSP's encoder
moves its tables and the camera's picture through the A-DSP's transfer block and drives the chip's hardware extensions
for image and video (`ngfxe-ip-tiku`'s `hwe`) through its `copr()` instructions, which the A-DSP's bus hands to them.
Played, a clip shows its first frame and stops, as the A-DSP does not yet play its sound. Its rows in
[the known limitations](../../../../../docs/reference/known-limitations.md) are keyed `ngfxe-node-tiku::…`.

`TikuBuilder::build` builds the node (`TikuNode`, with the agents `mcu`, `cdsp` and `adsp`) from its knobs
(`TikuOptions`); `board_facts` is what the assembly reads of a board without building its node. The blocks come from
`ngfxe-ip-upp` (the 2G body), `ngfxe-ip-wd2` and `ngfxe-ip-tiku`; the parts are the shared `ngfxe-part-*` models and
the power chip.

Design: [the machine](../../../../../docs/architecture/machine.md) and its
[TIKU node's numbers](../../../../../docs/architecture/machine.md#the-tiku-nodes-numbers).
