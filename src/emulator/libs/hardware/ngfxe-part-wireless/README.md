<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-wireless

The radios beside the cellular one: an FM tuner on pins and the stations it hears, and an IrDA transceiver. Layer
`models-part`, `no_std`, no allocation; the UPP and TIKU nodes wire each to the pins and buses their boards give it.

- `tea5767`: the FM tuner on a three-wire bus over pins (the pin kit's decoder in front of the chip's five
  registers), its enable on a separate pin or held on. Sections `tea5767` and the decoder's `three_wire`.
- `air`: the stations every tuner hears: five, each playing built-in sounds (`ngfxe-sounds`) as a function of guest
  time, and the chip's search. No state.
- `cim50m5a`: the TIKU boards' IrDA transceiver, powered by its shutdown line; the loopback echo is the infrared
  controller's.
