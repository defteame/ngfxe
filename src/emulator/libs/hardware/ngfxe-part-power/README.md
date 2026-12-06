<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-power

The battery cell and the charger scenario, and the battery-current gauge. Layer `models-part`, `no_std`; the UPP and
TIKU nodes fit them beside the power chip.

- `Battery`: the `--battery` pack, a Li-ion cell whose terminal voltage follows its charge and the current through it;
  its `battery` section.
- `BatteryWire`: the runner's half: the current from the UEM's charge switch less the phone's draw, and the hooks the
  UEM calls (the charge-current signal, the ADC's VBAT query).
- `Zocus`: the TIKU boards' current gauge on the power chip's CBUS lines, answering a constant measurement; its `zocus`
  section.
