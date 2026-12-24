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
checked by a second. What a person does with the phone, each scene against real time, is in
[`classes-tiku-scenes.toml`](classes-tiku-scenes.toml), run the same way: menus opened, a long list scrolled, the ringing
tones' previews, a recording played, the camera's viewfinder, the three Java games played with their keys, and the
operator's home page fetched over GPRS. On a TIKU die `--net` takes the cell in `ngfxe run`'s words, all but the internet
through this computer: `--net gprs=1,internet=operator` has the operator's own pages, and `run` and `exact` then print
the packets exchanged (`vnet: sndcp`). After its `speed` lines, `run` prints a
deterministic proxy (steps by kind, sleep skips, bus accesses, device phases), which native and wasm runs of a class
must agree on. A change meant to leave a hot path alone is proven with `cargo xtask code-diff` rather than timed.

## The real-time suite

Whether the 6230 keeps real time under heavy load, in the browser and on the desktop: the rows of
[`js/rt-rows.mjs`](js/rt-rows.mjs), each a stretch from a held state. Heavy Java, the project's own MIDlet suite
`tests/midlets/rt-load` (3D, sprites, per-pixel effects, collector churn, floating point, music, record store writes, and
all of them at once for five minutes), each scene flat out by the phone's own clock with its counts drawn as cells on
its bottom rows; the Gallery's large JPEGs zoomed and panned; every ringing tone previewed, the heaviest tune and the MP3
and AAC played, calls ringing with them; the camera's viewfinder in each mode and photos taken; QCIF clips at 30 frames a
second from the phone's memory and the card. Their media are the project's own (`tests/media`, the assets'
`test-media`).

[`js/rt-suite.mjs`](js/rt-suite.mjs) makes the die's card, the held states for one set of the phone's options (`bare`
as `ngfxe run` opens a phone, `a` the desktop app's network, `w` a page's), the page's list of the rows for
[`js/paced.mjs`](js/paced.mjs) and each row's arguments for the scene tool (`ngfxe-app-driver`'s `scene_speed`) and the
Chrome harness ([`js/app.mjs`](js/app.mjs)); it reads a scene's cells from a screenshot ([`js/cells.mjs`](js/cells.mjs)).
`paced.mjs --shots DIR` keeps each row's end screen with its cells, and every row reports where the renderer's time went
(the machine, the worker's own work, the page, the rest of the renderer with the audio among it); `--fake-camera` gives
Chrome a camera of its own. `rt-suite.mjs walk` holds a row's end screen to what its walk must show (a heavy-load
scene's own cells, else the scene tool's end screen at the same step): a timing whose walk went elsewhere is no verdict.
[`js/tunes.mjs`](js/tunes.mjs) writes the suite's two MIDI files. The timing legs are for a
quiet host; `tests/tests/tiku_load.rs` runs the rows with no timing, judged by what the phone shows and sounds, in the
default tier.

## A phone's day

[`days/`](days) holds what a person does with a phone in a few minutes, one file for each phone, so that phones of
different families are timed alike: from power-on to the idle screen, the main menu, a text message typed, a tune
played, a call taken and one made, a photo, the first Java game and the browser's home page, at the same pace
everywhere. A file has the keys and calls by their steps, the scenes as stretches of the run and the steps at which
its screens are kept. Both ways run it from power-on with nothing translated beforehand and the internet through the
operator only:

```text
scene_speed DIE --paced --operator --day days/6220.json --trace desktop.json --shots DIR
node js/paced.mjs --dist DIR --die DIR --scenes days/6220.json --family upp --trace --shots DIR --out chrome.json
node js/day.mjs --day days/6220.json --trace desktop.json --trace chrome.json
```

`paced.mjs --sessions 2` runs the day twice in one browser, the second time in a new phone after the page was loaded
again: a first visit and a next one, which starts with the profile the first left.

[`js/day.mjs`](js/day.mjs) reads both by the driver's own timeline: each scene's mean speed, its slowest guest second,
the share of slow ones, the pacer's resets, the sound's breaks and the machine's share of the time. A figure counts
only if the run's screens are the day's.

## Credits

The bench runs other programs and links none of them: [wasm-bindgen](https://github.com/wasm-bindgen/wasm-bindgen)'s
CLI (MIT or Apache-2.0) and [Binaryen](https://github.com/WebAssembly/binaryen)'s `wasm-opt` (Apache-2.0) for its
module; Node.js, Bun or headless Chrome to run it; and for WebKit, [Playwright](https://playwright.dev)'s build
(Apache-2.0), installed outside the repository.
