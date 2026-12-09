<!-- SPDX-License-Identifier: MPL-2.0 -->

# @ngfxe/fw-studio-ui

The firmware studio's page: the explorer, the Details, Hex and Die views, the Contents and Preview of a phone's flash
image, two images compared, the jobs and the log, drawn from what the studio's core sends. It runs over `@ngfxe/fw-studio-client` (the studio
worker in a browser, the Tauri transport in `ngfxe-fw-studio`, which embeds this build), the UI kit (`@ngfxe/ui-kit`) and
the previews (`@ngfxe/preview`), never the emulator's `@ngfxe/core`.

Its folders follow the emulator app's layers ([the app's README](../../../emulator/apps/ngfxe-app-ui/README.md)).

`npm run check` runs the type check, the lints and the unit tests (Vitest); `npm run build` writes `dist/`, and
`cargo xtask web` builds the page with the core's modules into the build's `studio/` folder. The end-to-end drivers in
`test/` are run by `ngfxe-tests`' `web_studio` and `desktop_studio`.
