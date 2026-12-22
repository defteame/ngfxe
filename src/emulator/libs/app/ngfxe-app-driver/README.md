<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-app-driver

The emulator's app with its machine: the session driver of a running phone, and the two hosts' loops over the shell
(`ngfxe-app-shell`, the app without a machine): the web core in the browser's worker (WebAssembly) and the desktop's
core natively (`ngfxe-desktop`). Layer `app-lib`; the page, through its TypeScript client `@ngfxe/core`, speaks
`ngfxe-app-proto` to either core. It reaches the machine only through the session, never a node, a model, a core or the
assembly ([the machine is a library](../../../../../docs/decisions.md#the-machine-is-a-library)).

- `driver`: a running phone: the session in slices, the key translator, the pacer, frames and sound, the host links,
  the status and lights, the kept state, the live camera and microphone, the internet and the virtual PC's cable.
- `switches`: the page's host switches onto a session, the only way a feature flag reaches a phone.
- `dsp`, `xlat`, `kept`, `display`, `probe`: the DSP a phone runs with, the translators' inspectors, what a phone's
  folder saves, the LCD as the canvas shows it, and an unpaced run to a step count.
- `web` (wasm32): the web core itself, its event loop, the launcher's requests over the shell's storage, imports and
  exports, the canvas, the audio worklet's port and the WebSocket links.
- `native` (feature `native`): the same driver on the desktop's threads, folders and sound (`cpal`), and a phone's files
  through a helper process ([a phone's files](../../../../../docs/architecture/apps.md#a-phones-files)).

What the driver and `ngfxe run` both do around a slice is `ngfxe-hostlink`'s. The virtual PC is a module of its own
(`ngfxe-web-pc` in the browser), lent the phone's cable.

## Building

`cargo xtask web` builds the web core's two WebAssembly modules into `@ngfxe/core`'s `wasm/` folder: the machine module
(`ngfxe_web_core`), which runs the stand-in and leaves LLE mode out, and the LLE module (`ngfxe_web_core_lle`, the
feature `dsp-lle`), which `@ngfxe/core`'s worker loads when a page asks for the phone's own DSP code
([which runs by default](../../../../../docs/architecture/processors-and-dsp.md#which-runs-by-default)). It checks each
module's graph (no GUI toolkit, no PC, no LLE mode in the machine module) and its size budget; `npm run preview` serves
the result. The pre-built images are the worker script's: it fetches and checks them and installs a die through the
core's `import`. Natively the binary `ngfxe-web-core` only prints what it is; with the feature `native` and
`--files-helper` it is the desktop's files helper, for the tests.

The native tests need the feature: `cargo test -p ngfxe-app-driver --features native`. `examples/native_speed.rs`
measures the machine's speed natively three ways over the same steps:

```text
cargo run --profile desktop -p ngfxe-app-driver --features native --example native_speed -- DIE [--from N] [--to N]
```

`examples/glass_sheet.rs` paints a monochrome display's glass at its sizes and lights on one sheet, to set a display
part's values by.

Design: [one UI, three hosts](../../../../../docs/architecture/apps.md#one-ui-three-hosts) and
[the desktop app](../../../../../docs/architecture/apps.md#the-desktop-app).
