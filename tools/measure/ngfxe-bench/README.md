<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-bench

The speed bench: how fast the machine runs each speed class of [`classes.toml`](classes.toml) (boot, idle, menus, a
call, GPRS, a Java game, the camera's viewfinder), as an interleaved A/B of CPU time per class: against a base commit's
build, each class gated at its A/A floor, and against its own wasm and browser builds. A `dev` crate, never shipped:
natively a program, on `wasm32` the same machine as a module for Node, Bun and the browsers.

`cargo xtask bench --aa|--base REV|--wasm|--browser` builds what it needs and runs it; the long tier runs it too. The
program's own commands (`ngfxe-bench` prints their usage):

| Command | What it does |
|---|---|
| `classes --aa` | the A/A calibration: this build on both sides, each class's floor kept in the cache |
| `classes --base EXE` | a base commit's bench against this one, each class gated at its floor |
| `classes --wasm DIR` | the same machine in wasm under Node |
| `classes --browser DIST` | the web app's core in headless Chrome |
| `run BUILD --steps N` | the machine alone on a build's die, with LLE mode's levers and the translators' switches |
| `ab --a CMD --b CMD` | any two commands that print a `speed` line, run alternately |
| `exact` | a lever's exactness: each LLE class with and without it, compared at N points, byte for byte |
| `tiku IMAGE --build B --steps N` | the 6230's machine timed (feature `tiku`) |

A class runs from a held state, a snapshot made once with a built `ngfxe` (`--ngfxe EXE`) by the trials' build
table's maker (`ngfxe_trial_builds::held`) and kept in the cache, never in git.

The 6230's classes (the TIKU family, being brought up) are in [`classes-tiku.toml`](classes-tiku.toml), apart, so a
bench without the family runs the others as before. A bench built with the feature `tiku` runs a TIKU die in `run`, and
`classes --classes tools/measure/ngfxe-bench/classes-tiku.toml --ngfxe EXE` runs them against an `ngfxe` built with it.
The family's run takes no scripted user yet, so its held states are reached by presses to a step, in one `ngfxe run`
checked by a second. After its `speed` lines, `run` prints a
deterministic proxy (steps by kind, sleep skips, bus accesses, device phases), which native and wasm runs of a class
must agree on. A change meant to leave a hot path alone is proven with `cargo xtask code-diff` rather than timed.

## Credits

The bench runs other programs and links none of them: [wasm-bindgen](https://github.com/wasm-bindgen/wasm-bindgen)'s
CLI (MIT or Apache-2.0) and [Binaryen](https://github.com/WebAssembly/binaryen)'s `wasm-opt` (Apache-2.0) for its
module; Node.js, Bun or headless Chrome to run it; and for WebKit, [Playwright](https://playwright.dev)'s build
(Apache-2.0), installed outside the repository.
