<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-sensor

Sensor parts that measure the world around a phone for its software to read: a compass's converter on the power
chip's control bus and a thermometer on its converter. Layer `models-part`, `no_std`, no allocation; the UPP node fits
them where its board has them (the 5140's) and maps the framework's sensor settings to them.

- `magic`: the 5140's compass, a two-axis magnetoresistive sensor read by Nokia's MagIC converter on the power chip's
  CBUS; a measurement gives the field a person sets, turned to the direction the phone points. Its `magic` section.
- `ntc`: the 5140's thermometer, an NTC on a divider: what the power chip's two channels read for a temperature a
  person sets. It holds no state.
- `setting`: what a person sets (`Sensor`: the heading, the field, a turn, the temperature).
