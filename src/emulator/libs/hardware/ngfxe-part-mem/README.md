<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-mem

Memories: the NOR flash die and its attachment to the bus, the SDRAM as a plain store, and NAND behind an adapter or a
DiskOnChip's controller.
Layer `models-part`, `no_std`. SRAM and PSRAM are plain stores of the bus and have no model here.

- `nor::Nor`: the die, with both command sets (AMD/JEDEC and Intel/Sharp), the CFI query and ID planes, timed
  program, erase and suspend, and read-while-write banks (`--nor-instant` drops the timing).
- `nor::NorAttach`: the flash window and the raw alias; `nor::NorSection`, the `nor` section, which saves only the
  array's changed chunks.
- `sdram::Sdram`: an SDRAM die as a store of exactly its size.
- `nand::NandAdapter`: NAND behind the TIKU boards' adapter (the `nand-adapter` row of
  [the known limitations](../../../../../docs/reference/known-limitations.md)).
- `docg3::DocG3`: the Mobile DiskOnChip G3, a NAND of one or two dies behind its own controller, with its two error
  codes.

A part's facts (its sector map, timing, JEDEC identity) are `ngfxe-parts`' literals.
