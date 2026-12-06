<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-xlat-testkit

The translator's test support: an ARM-shaped toy guest and its run loop, the compile schedules a test decides, and the
C55x's recorded worlds with their lockstep driver. A `dev` crate, never shipped, `no_std` like the translator, so that
`ngfxe-xlat-web` builds it for the browser too.

- `toy`: the toy guest, the proof that the engine assumes no C55x; `toy::check` holds an executor to the interpreter.
  This crate's tests, the native and wasm executors' tests and `cargo xtask xlat-web gate` run it.
- `run`: the toy's run loop, a dispatcher of the plainest kind over any guest and executor.
- `sched`: an executor whose compiled blocks come back on a schedule the test decides (delayed, reordered, starved),
  for `ngfxe-tests`' translator trials and the bench's `run --xlat sched:SPEC`.
- `replay` (feature `replay`; `lsd1` adds a world from an LSD1 trace): the C55x's recorded worlds and the lockstep
  driver, for `ngfxe-tests`' `xlat_lockstep`, `ngfxe-xlat-web` and `ngfxe-lab`.

A recorded world comes from firmware: it is read from the data roots at run time and never kept in the repository.
