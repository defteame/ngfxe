<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-trial-builds

The trials' build table: every build the catalogue registers, with its status and the filters a trial states its
needs with, the builds' measured facts, the DSP mode a build was recorded in, the knobs and the bench's held states. A
`dev` crate, never shipped, shared by the trials (`ngfxe-tests`, which re-exports it), the A/B (`ngfxe-parity`), the
bench (`ngfxe-bench`) and the radare2 comparison (`ngfxe-c55x-radare`), so that none of them takes the trials' package.

- `builds()`, `Builds`, `TestBuild`: the table and its filters (`trialled`, `lle`, `menus`, `camera`, `having`, …): a
  trial names no build; it says what it needs and runs on every build that has it.
- `upp`: the `upp` family's builds as the trials measured them, each fact beside its build with where it was measured.
- `FROZEN_FIELDS`: the fields `tests/scenarios/builds.toml` may hold (`menus`, `signatures`); the file gains no other.
- `recorded_dsp`, `knob`, `held`: the DSP mode a build was recorded in; a trial's knobs from the environment; the
  bench's held states (their maker with the feature `held`).

To add a build: its `Build` in its product's file (the catalogue); once the trials run on it, its entry in
`tests/scenarios/builds.toml`, its row in its family's file (`src/upp.rs`) and its goldens. No trial is edited; the
trials' `tests/tests/build_table.rs` pins the table in `tests/golden/build-table.tsv`. The feature `tiku` adds the
`tiku` family's builds.
