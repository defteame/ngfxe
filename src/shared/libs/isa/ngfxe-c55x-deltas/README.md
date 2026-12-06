<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-c55x-deltas

The Lead3 delta register: every place where the Lead3, the early C55x DSP core inside the UPP, departs from Texas
Instruments' revision-2 documents or where they leave it open, each row with its evidence, its hypothesis, the test that
decides it and the knob that selects it. A `no_std` library of the `isa` layer with no dependency, holding facts alone,
so two implementations written apart read it: the core (`ngfxe-isa-c55x`, `ngfxe-cpu-c55x`) and the reference
(`ngfxe-c55x-ref`). The crate docs list its modules; none of the documents the rows cite is in the repository.

The rows cite the six target builds by family and version: family A is RH-20's 04.08 and 06.34, family B RM-37's 03.10,
04.10, 04.20 and 04.40. `tests/register.rs` holds the register's shape (unique ids, known sources, a deciding test for
every open row, the status table against SPRU371F's Figure 2-16). The design:
[the Lead3 DSP](../../../../../docs/architecture/processors-and-dsp.md#the-lead3-dsp).

## Credits

The facts come from TI's public documents, read for facts: the CPU reference guide
([SPRU371F](https://www.ti.com/lit/ug/spru371f/spru371f.pdf)), the mnemonic and algebraic instruction set guides
([SPRU374G](https://www.ti.com/lit/ug/spru374g/spru374g.pdf),
[SPRU375G](https://www.ti.com/lit/ug/spru375g/spru375g.pdf)) and the others `sources` lists; from TI's patents and
other projects' tools, as facts only [R]; and from the six builds' own DSP code, read at test time.
