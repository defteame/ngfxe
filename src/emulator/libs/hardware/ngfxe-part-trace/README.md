<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-trace

The firmware's trace window on a board chip select: OSMO, a write-only window of message ports where the phone's
software writes its trace, outside the SoC. Layer `models-part`, `no_std`; the UPP and TIKU nodes map it where their
wiring places it, and its messages are the lines a run prints.

- `Osmo` (`osmo`): the sink. Each message closed on the command port becomes one output line and one DR4T record; its
  `osmo` section.
- `OsmoConfig`: the board's window from the node's wiring (its base, its ports and the tick messages are stamped in).
- `OsmoMsg`: one closed message.
