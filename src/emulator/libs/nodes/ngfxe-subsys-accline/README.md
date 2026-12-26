<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-subsys-accline

The Pop-Port's accessory line as nodes compose it: the engine behind it (`ngfxe_ip_upp::pup::accline`), the accessory
on it (`ngfxe_part_input::aci`) and the switch of the accessory's supply. Layer `subsystems`, `no_std`; the UPP's and
TIKU's nodes use it.

- `AccLineFit`: both ends of the line and their state (the section `accline`). The node hands it PUP's accesses of the
  engine's registers, asks it for the line's reading at a conversion, tells it when the supply is switched, and ticks
  it at its due.
- `Vout`: where the board switches the supply, a GenIO pin or the power chip's output.
- `AccessoryFit`: the accessory a session fits, or the port with nothing on its line.

It reads no descriptor ([the descriptor rule](../../../../../docs/architecture/overview.md#descriptor-rule)): the node
hands it plain facts.
