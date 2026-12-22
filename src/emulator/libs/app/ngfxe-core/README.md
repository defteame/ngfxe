<!-- SPDX-License-Identifier: MPL-2.0 -->

# @ngfxe/core

The web core's typed client, its worker scripts and their layers, the page's flash image builds, a mock, and what only
the emulator's desktop shell answers. The web app (`@ngfxe/app-ui`) runs its phones through it. The core itself (the
Rust machine with the LCD, sound, storage and key map: `ngfxe-app-driver`) runs in a dedicated worker, or natively
inside the desktop app; a page talks to it through `NgfxeCore`, never `postMessage`.

```ts
import { createCore } from "@ngfxe/core";

const core = createCore(); // or new MockCore(), of "@ngfxe/core/mock"
await core.ready(); // rejects when the core speaks another protocol
const model = await core.library(); // its phones and flash images
const key = await core.makePhone(model.images[0].key, "My 6220", model.defaults, "lle");
core.attachDisplay(canvas, { scale: 2 }); // the canvas's control goes to the core
const face = await core.open(key, model.defaults); // resolves once the phone runs
core.on("status", (s) => render(s)); // every event is typed; `on` returns its unsubscribe
```

- `createCore(options)`: a core over the transport the host has: inside the desktop app's web view the desktop's IPC
  (`src/desktop-transport.ts`, over `@ngfxe/host-web`'s Tauri transport), else the core's worker, or
  `options.endpoint` (a `MessagePort` under Node). `ready()` reports what the host can do.
  `createCore({ dsp: "lle" })` starts the core's LLE module, so every phone runs its own DSP code.
  `createCore({ family: "tiku" })` starts the 6230's family's module, which runs every phone, and `families` lists
  the families a page offers apart: their models added to `firmware()`, their packages built by their own factory
  module (`src/families.ts`).
- `NgfxeCore` (`src/api.ts`): the interface, each member documented.
- `@ngfxe/core/mock`: `MockCore`, a fake phone with no WebAssembly, for tests and the app's `?core=mock`.
- `@ngfxe/core/desktop`: what only the emulator's desktop shell answers (the monitor's DPI, where the program keeps its
  data).
- The worker's layers, in TypeScript beside the module: the pre-built images (`src/images/`, twins of `ngfxe-images`'
  and `ngfxe-registry`'s rules), content installs and personal data through the PC's own module (`src/content/`), the
  built-in sounds (`src/sounds/`) and the flash image builds (`src/factory/`).
- `src/generated/`: the protocol's types and the cases that hold the page's twins to the Rust, written by
  `cargo xtask gen ts` (`--check` fails when they are stale); never edit them by hand.

What both desktop programs' pages share (the transports, the page in a desktop window, the programs' updates) is in
`@ngfxe/host-web`.

## Live sources and privacy

A live camera's frames and a live microphone's sound are personal data. The core takes them into the phone and forgets
them: a phone's replay log never keeps them, so a log of a session with a live source does not replay. Only a
log-taking tool keeps them (`ngfxe run --log`; the live trial, through `keepLiveInputs`). Show when a source is live
(`status.live_camera`, `live_mic`), and call `getUserMedia` from a click on a secure page. Ask for the microphone
without the browser's processing: the phone's own sound path is what counts, and noise suppression takes a steady tone
for noise.

What `readPersonal` gives (other people's names, numbers and messages) is the page's alone: the core keeps no copy. Never
store or log it, and drop it when the phone stops or goes back to a snapshot.

## Building and testing

`cargo xtask web` builds the core's modules, the PC's, the factory's and the sounds' into `wasm/` (only their
declarations are committed) and regenerates the types; `npm run preview`, at the repository's root, then serves the web
app at `/app/`, this package's demo (`demo/`) at `/core/` and the firmware studio at `/studio/` from one origin.
`npm run check` runs the type check, lint, format check and tests (Vitest); under Node, `test/node-core.ts` runs the
real core in-process with memory for storage.

Design: [one UI, three hosts](../../../../../docs/architecture/apps.md#one-ui-three-hosts).
