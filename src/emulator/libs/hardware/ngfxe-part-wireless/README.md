<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-wireless

The radios beside the cellular one: an FM tuner on pins and the stations it hears, an IrDA transceiver and three
Bluetooth modules. Layer `models-part`, `no_std`, no allocation; the nodes wire each to the pins and buses their boards
give it.

- `tea5767`: the FM tuner on a three-wire bus over pins (the pin kit's decoder in front of the chip's five
  registers), its enable on a separate pin or held on. Sections `tea5767` and the decoder's `three_wire`.
- `air`: the stations every tuner hears: five, each playing built-in sounds (`ngfxe-sounds`) as a function of guest
  time, and the chip's search. No state.
- `cim50m5a`: the TIKU boards' IrDA transceiver, powered by its shutdown line; the loopback echo is the infrared
  controller's.
- `bc213143a`: the 6230's Bluetooth module (CSR's BlueCore2 in Nokia's module) at its UART and five lines: the link's
  handshake, the stack's start, the transport's first commands, sleep and wake on the lines, and `hci`'s controller for
  the Bluetooth menus. No links and no other device. Section `bc213143a`.
- `bluecore2`: the 7610's Bluetooth chip (ST's TJA4, CSR's BlueCore2 at its interface) at its UART and five lines: the
  link's handshake, its start with its version and its persistent keys, sleep and wake. Section `bluecore2`.
- `lrb5`: the 6600's Bluetooth module (Nokia's LRB-5) at its six CBUS registers and its interrupt line: its start, the
  packets both ways, sleep and wake. Section `lrb5`.
- `controller`: the Bluetooth controller itself, for any module's transport: searches, names, links and their data with
  both flow controls, pairing's outcome, roles and modes, with the other device a station on the air
  (`ngfxe-bluetooth`). Nested in its module's section.
- `hci`: what the 6230's module does behind its UART instead of `controller`: the standard commands a phone sends with
  nobody around. No state of its own.
