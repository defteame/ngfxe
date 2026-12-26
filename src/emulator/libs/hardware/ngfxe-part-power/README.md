<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-power

The battery cell and the charger scenario, and the battery-current gauge. Layer `models-part`, `no_std`; the UPP,
TIKU and WD2 nodes fit them beside the power chip.

- `Battery`: the `--battery` pack, a Li-ion cell whose terminal voltage follows its charge and the current through it,
  its last percent falling to the pack's cut-off; its `battery` section.
- `BatteryWire`: the runner's half: the current from the UEM's charge switch less the phone's draw, and the hooks the
  UEM calls (the charge-current signal, the ADC's VBAT query).
- `Pack`: the TIKU and WD2 nodes' battery at the power chip's converter: full for good, or a `Battery` behind a
  `BatteryWire` where a charge is chosen; the current its gauge reads.
- `Scale`: the lines a phone's software reads VBAT and ICHAR by, from its board; the UPP phones' are `battery`'s
  constants.
- `Zocus`: the current gauge on the power chip's CBUS lines (the TIKU EDGE boards', the 7610's), answering a constant
  measurement, its identity register as its board configures it (`ZocusConfig`); its `zocus` section. Where the board
  wires its interrupt pin (the 7610), `Period` keeps its integration periods (section `zocus.period`): each one's end
  sets its status, a 1 written clears it, and its interrupt follows the status its mask lets through.
