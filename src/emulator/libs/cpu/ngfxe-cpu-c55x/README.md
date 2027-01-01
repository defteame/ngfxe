<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-cpu-c55x

The Lead3 core, the early TI C55x inside Nokia's UPP that runs the phone's DSP program: an instruction-set simulator
with the three units' semantics, the address engine in both page models, the pre-decode cache, interrupts and repeats,
the cost and instruction-cache models for time, and its state section. Layer `cores`, `no_std`; the Lead3 subsystem
(`ngfxe-subsys-lead3`) runs it in a node's DSP slot, and the translator's C55x front end (`ngfxe-xlat-c55x`) compiles
its code through the surface in `xlat`.

- `Lead3<B: C55xBus>`: the core, with `Processor`, `RunOn`, the debug port and a step API. `Config::lead3()` is the
  firmware's machine (the default); `Config::rev2()` is TI's manuals' revision 2, for their conformance examples.
- Every unknown (an undecoded form, an undeclared MMR, an access nothing decodes) stops the run with a `StopReport`,
  never a silent no-op. A node may have the core leave out an instruction that decodes and has no known effect
  (`Lead3::leave_out`); it gets the report all the same.
- The decoder is `ngfxe-isa-c55x`'s; the Lead3's status-bit layout comes from `ngfxe-c55x-deltas`.
- `save`: the core's state copied in memory (`C55xSave`), for a node that runs the core ahead and may set it back.

Features: `trace` writes and reads LSD1 instruction traces ([the format](../../../../../docs/formats/lsd1.md));
`harness` is the bare test harness (`BareBus`) and `faults` the mutation tests' planted defects, both for tests and never shipped.

## Tests

The tiers are `cargo xtask validate`'s: the default tier adds the firmware trials (skipped loudly without the dies),
the long tier the heavy `--ignored` runs.

| Check | What it is | Where | Run by |
|---|---|---|---|
| the encoding round trip | the encoding table round-trips through the encoder and the decoder | `ngfxe-isa-c55x`'s `tests/table.rs` | fast |
| the image descent | the decoder's descent over each build's DSP image | `tests/tests/dsp_image.rs` | default |
| the radare2 comparison | the decoder against a stock radare2 | `cargo xtask dsp r2-compare` | long |
| the decode differential | the decode differential against the reference, on random rows and bytes and the firmware's code | `tests/tests/c55x_decode.rs` | fast, long; default over the firmware |
| the worked examples | TI's worked examples as vectors, in the revision-2 page model | `tests/examples.rs`, `tests/worked/` | fast |
| the row differential, the pair differential | every row against the N-version reference (`ngfxe-c55x-ref`) from random, edge-biased states; as a pair's second member; the reserved bits both stop at | `tests/tests/c55x_rows.rs` | fast, long |
| the program differential | random short programs compared at every boundary | `tests/tests/c55x_sequences.rs` | fast, long |
| the trace replay | the builds' LSD1 traces replayed on the reference | `tests/tests/c55x_replay.rs` | default, long |
| the mode matrices | against the reference, and by hand from the manuals | `tests/tests/c55x_modes.rs`, `tests/addressing.rs`, `tests/a_unit.rs` | fast, long |
| the mutation tests | mutation testing and the planted fault tables | `mutants.toml`, `mutants-heavy.toml`, `tests/faults.rs` | by hand (the commands at their heads) |

The crate's own `tests/` hold each unit's cases (`a_unit`, `p_flow`, `p_repeat`, `p_interrupt`, `pairs` …); `smoke`
and `p_firmware` are the default tier's trials over the dies.

## Sources

Written from Texas Instruments' public manuals, read for facts and re-typed with their pages: SPRU371F (the CPU),
SPRU374G (the mnemonic instruction set) and SPRS076 (the C5510's memory-mapped registers); the instruction cache's
timing follows US patent 6,658,578 [R]. The Lead3's departures from revision 2 are the firmware's evidence. No other
project's decoder or simulator was read or copied; the N-version reference is written apart and shares nothing with
this crate. radare2 (LGPL-3.0), run as a separate program, is the radare2 comparison's independent reading.

Design: [the Lead3 DSP](../../../../../docs/architecture/processors-and-dsp.md#the-lead3-dsp) and
[how processors are checked](../../../../../docs/architecture/processors-and-dsp.md#how-processors-are-checked).
