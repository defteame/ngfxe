<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-input

Input parts that bring a person's actions to a phone from outside its keypad: a functional cover on its contacts' bus,
an identified accessory on the Pop-Port's accessory line, a keyboard behind a controller of its own, and the controller
of a touch screen. Layer `models-part`, `no_std`. The UPP node fits the first two at a board's connector (`--fit cover=fun-shell`,
`--fit pop-port=car-kit`) and wires them to its pins and its accessory-line engine; the OMAP1 node puts the keyboard's
controller on its I²C and the touch controller on its MicroWire.

- `cover`: the 3220's clip-on Fun Shell (CC-140D), an I²C target the phone works by hand, with its supply and interrupt
  line and its `cover` section. `cover::link`: the link and the Phonet messages it carries. `cover::push`: the suite in
  the cover's memory, installed through the phone's file system.
- `aci`: an identified accessory (a car kit, a loopset, a music stand), which can be plugged in and pulled out while
  the phone runs; part of the UPP node's `accline` section.
- `cop8`: the Communicators' keyboard controller at its bus: the keys, the lid, its interrupt and its reset line, with
  its `cop8` section. Its own program is not at hand.
- `tsc2046`: TI's controller of a resistive touch screen of four wires: the positions and the contact's two voltages as
  a driver reads them, and the pen line, with its `tsc2046` section.

`tests/tests/cover_trial.rs` and `tests/tests/accessory_trial.rs` run both on the firmware.
