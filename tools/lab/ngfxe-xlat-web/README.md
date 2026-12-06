<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-xlat-web

The translator's browser executor run over recorded worlds inside a JavaScript engine: the lockstep test in Node and
Chrome, the toy guest's leg, the 80 K preset's leg, and the measurements in V8, JavaScriptCore and WebKit. A `dev`
crate, never shipped: on `wasm32` a wasm-bindgen module (`src/web.rs`'s `Harness`) driven by the scripts in `js/`;
natively a program that only says what it is.

A world is a recording of the DSP in the machine, rebuilt so that the core runs it over memory alone
(`ngfxe_xlat_testkit::replay::World`). The harness replays it by the interpreter alone, by the translator over the
browser executor (`ngfxe-xlat-wasm`), and with the two in lockstep: the browser executor compiles and calls WebAssembly
through the engine that runs it, so it is held to the interpreter here, inside one.

It runs only through `cargo xtask xlat-web`: `build` (the module, the page and the drivers, into the target), `gate`
(four legs, a step of the default tier: the toy guest and the 80 K preset in Node, then every recorded world through
the lockstep test in Node and in headless Chrome's module worker), `run ARGS…` (`js/run.mjs` in Node) and
`browser ARGS…` (`js/browser.mjs`). Without Node nothing runs, without worlds only the first two legs do, and without
Chrome (`NGFXE_CHROME`) the last is skipped, each said in the summary. The worlds are every `*.xlw` file in the cache's
`xlat-worlds/`, made by `ngfxe-lab worlds` on a computer that has the dies; they come from firmware, so they are never
committed.

## Credits

It runs [wasm-bindgen](https://github.com/wasm-bindgen/wasm-bindgen)'s CLI (MIT or Apache-2.0) and
[Binaryen](https://github.com/WebAssembly/binaryen)'s `wasm-opt` (Apache-2.0) over its module, and Node.js, Bun,
headless Chrome or [Playwright](https://playwright.dev)'s WebKit build (Apache-2.0) to run it; none of them is linked.
