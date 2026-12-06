<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-c55x-ref

The N-version reference of the Lead3 DSP core: a second C55x written apart from the core (`ngfxe-cpu-c55x`), with its
own decoder transcribed from SPRU375G and a deliberately naive executable specification, both page models, and the
differential drivers the core is tested with. A `dev` crate, never shipped (`no_std`, no `unsafe`, no host access, no
floating point): clarity over speed, and every case its sources leave undefined a stop, never a guess.

Independence is the point: no dependency on `ngfxe-isa-c55x`, `ngfxe-cpu-c55x` or `ngfxe-xlat-c55x`, directly or
through any chain (`repo-policy.toml`'s `[layers.forbidden]`, held by `cargo xtask check-layers`). The two sides share
only `shared` (machine state, a row identity and raw field bits) and the delta register (`ngfxe-c55x-deltas`); the core
meets this crate through its adapter, `ngfxe-c55x-kit`. A disagreement changes this crate only where its own sources
decide.

- `table`, `pattern`, `decode`, `encode`: Table 6-1's 393 rows with their pages, re-typed from SPRU375G; the decoder;
  an encoder for the tests.
- `model`: the executable specification: registers per page model, addressing, exact-integer arithmetic, the rows'
  semantics, the machine (packets, repeats, interrupts, IDLE, resets).
- `diff`: the drivers (the decode, row, program, pair and mode-matrix differentials) against any `C55xUnderTest`, each
  case's seed printed with a mismatch so that it replays alone (`NGFXE_TEST_SEED` replaces the defaults).
- `fault` (feature `faults`): defects planted at this crate's own sites, which the core's tests must catch.

Its tests run in the fast tier: the manuals' worked examples, the sequencer, addressing, every row's decoding, the delta
register, the drivers against themselves and against wrappers broken on purpose. The heads of `mutants.toml` and
`mutants-heavy.toml` give the mutation runs' commands ([cargo-mutants](https://github.com/sourcefrog/cargo-mutants),
MIT, installed apart). The design:
[how processors are checked](../../../docs/architecture/processors-and-dsp.md#how-processors-are-checked).

## Credits

Written from Texas Instruments' public manuals, read for facts and re-typed, never copied: the algebraic instruction
set guide ([SPRU375G](https://www.ti.com/lit/ug/spru375g/spru375g.pdf)) and the CPU reference guide
([SPRU371F](https://www.ti.com/lit/ug/spru371f/spru371f.pdf)); TI's patents as facts [R]. No other implementation
is read (radare2, gDSPsim, IDA): an error both sides shared would prove nothing.
