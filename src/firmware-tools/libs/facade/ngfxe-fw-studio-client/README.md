<!-- SPDX-License-Identifier: MPL-2.0 -->

# @ngfxe/fw-studio-client

The firmware studio's client: the studio protocol's commands to the studio's core and its events back, whatever carries
them. An npm package of the firmware tools, used by the studio's page (`@ngfxe/fw-studio-ui`); of the web packages it
takes `@ngfxe/host-web` alone, never the emulator's `@ngfxe/core`.

- `src/index.ts`: the client (`createStudio`, `StudioClient`) and the protocol's types.
- `src/worker.ts`, `src/engine.ts`: in a browser, the studio worker (the core's module, `ngfxe_fw_studio`) and the
  engine's worker it starts (`ngfxe_fw_studio_worker`); on the desktop, `@ngfxe/host-web`'s Tauri transport instead.
- `src/generated/studio.ts`: the protocol in TypeScript, generated from `ngfxe-fw-proto` by `cargo xtask gen ts`.
- `wasm/`: the two modules' declarations, written by hand; `cargo xtask web` builds the modules beside them.

`npm run check` runs its type check, lints and unit tests; the gate's fast tier runs them with the other web packages.
