<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-wireless

The radios beside the cellular one: an FM tuner on pins and the stations it hears, an IrDA transceiver, three Bluetooth
modules and a wireless network's controller. Layer `models-part`, `no_std`; the nodes wire each to the pins and buses
their boards give it.

- `tea5767`: the FM tuner on a three-wire bus over pins (the pin kit's decoder in front of the chip's five
  registers), its enable on a separate pin or held on. Sections `tea5767` and the decoder's `three_wire`.
- `air`: the stations every tuner hears: five, each playing built-in sounds (`ngfxe-sounds`) as a function of guest
  time, and the chip's search. No state.
- `outputs`: what a receiver's left and right outputs carry, as words on an analogue line to another node, and the sound
  a word stands for. No state.
- `cim50m5a`: the TIKU boards' IrDA transceiver, powered by its shutdown line; the loopback echo is the infrared
  controller's.
- `bluecore2`: CSR's BlueCore2 at its UART and its lines, the 7610's (ST's TJA4) and the 6230's: the link's handshake,
  its start with its version and its persistent keys, sleep and wake. Section `bluecore2`.
- `bc213143a`: the 6230's Bluetooth module (that chip in Nokia's module): its own numbers, and what the phone's stack
  does with it. No state of its own.
- `lrb5`: the 6600's Bluetooth module (Nokia's LRB-5) at its six CBUS registers and its interrupt line: its start, the
  packets both ways, sleep and wake. Section `lrb5`.
- `controller`: the Bluetooth controller itself, for any module's transport: searches, names, links and their data with
  both flow controls, pairing's outcome, roles and modes, with the other device a station on the air
  (`ngfxe-bluetooth`). Nested in its module's section.
- `tnetw`: TI's IEEE 802.11b controller at its driver's interface, on a processor's memory bus: its start, its
  settings, and a search that finds no network. Section `tnetw`.
