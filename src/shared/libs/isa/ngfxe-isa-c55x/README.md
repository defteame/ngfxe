<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-isa-c55x

The Lead3 DSP's instruction set (TI's early C55x, inside the UPP) as data: the encoding table, the length engine, an
encoder for tests and a disassembler in TI's mnemonic syntax. A `no_std` library of the `isa` layer with no emulator
dependency, used by the DSP core (`ngfxe-cpu-c55x`), the translator's C55x front end and the firmware tools
(`ngfxe-fw-mcu`, `ngfxe-fw-analyze`), which read DSP code as the core does. The crate docs list its modules; an
unknown head decodes as an explicit unknown, never as a no-op.

`tests/table.rs` holds every row to the manual and to `ngfxe-c55x-deltas` (every Lead3 row and every unassigned head is
a row there); `tests/disasm.rs` checks the syntax on the manuals' own examples; `tests/later` holds the table to the
manual of a later core too, which uses some of the bits ours reserves (`src/later.rs`).

## Credits

Written from Texas Instruments' public manuals, read for facts:
[SPRU374G](https://www.ti.com/lit/ug/spru374g/spru374g.pdf) (the instruction set) and
[SPRU371F](https://www.ti.com/lit/ug/spru371f/spru371f.pdf) (the CPU), and, for what a later core has in the bits these
reserve, [SWPU067E](https://www.ti.com/lit/ug/swpu067e/swpu067e.pdf) (revision 3's instruction set); no table or text of
theirs is copied. A stock [radare2](https://github.com/radareorg/radare2) (LGPL-3.0), run as a separate program, settled
two operand orders the manuals leave open, and TI's patent US 6,658,578 describes the soft-dual packets [R]; no other
project's decoder was read.
