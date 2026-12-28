<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-display

LCD controllers and panels: command sets, panel RAM, the glass and its RGB888 rendering. Layer `models-part`, `no_std`;
the UPP and TIKU nodes fit the panel a board names, the WD2 and OMAP1 nodes their own.

- `Lcd`: the controller (DCS decoder, 132 × 132 RAM, read-back, reset line) and the glass it lights, rendered as RGB888
  for screenshots and screen hashes. The DCT4 page-addressed monochrome model uses the same fixed state backing while
  exposing its 84 × 48 packed-bit glass.
- `Dcs16` (`dcs16`): the WD2 boards' controller, a DCS set with 16-bit column and page addresses into a RAM of its
  panel's size (the 7610's module 4850831, 176 × 208), with its `lcd.dcs16` section.
- `RgbPanel` (`rgb`): the command port of a panel with no RAM, whose pixels the chip's display controller sends (the
  9500's inner display, module 4850839), with its `lcd.rgb` section.
- `RegisterPanel` (`register`): the port of another such panel, whose words are a register and its value (the 7710's
  display, module 4850371), and the small picture it shows by itself, with its `lcd.register` section.
- `cmds`: the DCS, page-addressed monochrome, serial and parallel command tables.
- `geometry`: the four colour display layers, the DCT4 84 × 48 constants and `LcdView`, the cells the glass shows.
- `panel`: the panels by the names a board's part list uses (`lds172`, `x4`, `sed15g10ito`, `amazon`,
  `display-mono-84x48`, `s6b0727`, and the parallel port's `lr38860` and `seiko-4850339`).
- `parallel`: the 8-bit 8080-style transport of the TIKU and WD2 boards' panels, with its `lcd.bus` section.
- `state`: the `lcd` and `lcd.te` sections.
