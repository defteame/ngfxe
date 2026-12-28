<!-- SPDX-License-Identifier: MPL-2.0 -->

# @ngfxe/app-ui

The emulator's web UI (the launcher, the phone, its menus and dialogs, the Skins page and the skin editor): React and
strict TypeScript, built with Vite, its state in Zustand, over `@ngfxe/core`, which runs the machine, draws the LCD and
keeps the sound, the storage and the key map. An npm package of the repository's web workspace; the desktop app shows
the same UI ([one UI, two hosts](../../../../docs/architecture/apps.md#one-ui-two-hosts)). Its look is Monolith
(`@ngfxe/theme-default`) on Tailwind CSS v4 and the shared kit `@ngfxe/ui-kit` (shadcn/ui over Radix), with lucide's
icons, sonner's toasts and self-hosted Geist fonts ([the UI](../../../../docs/architecture/ui.md)).

## Its layers

A file imports its own layer and those below it.

| Layer | What |
|---|---|
| `src/app/` | the entry: the router, the store's real dependencies (`page.ts`), the command palette, the toasts, the page's key listeners |
| `src/features/` | what a person does, a folder each: `home/`, `new-phone/`, `phone/`, `configuration/`, `skins/`, `skin-editor/` (its own chunk) … |
| `src/store/` | the app's state: one Zustand store (`store.ts`) with its domain slices and its UI slice. Beside it: the skin editor's session (`features/skin-editor/session.ts`) and its side stores, made and dropped with the editor; and two page-wide stores, the install offer (`install.ts`, which outlives the core) and the editor's shortcut switch (`features/skin-editor/Shortcuts.tsx`) |
| `src/model/` | the app's logic, no React: `library/`, `options/`, `skin/`, `skin-edit/`, `lights/`, `status/` … |
| `src/core/` | the boundary: the `Core` interface over `@ngfxe/core`, the demo core, the environment, the flags |
| `src/shared/` | below everything: the page's layout and its shells' helpers (`layout/`), the mark (`brand/`), a phone's picture (`picture/`), small helpers (`lib/`) |

Beside them: `src/pass/` (the access link's page), `src/sw/` (the service worker, which takes only `model/`),
`src/diag/` (a development build's diagnostics collector), `src/styles/` and `src/test/`; a unit test sits beside its
subject. A feature reaches another only through its `index.ts`; a value of `@ngfxe/core` is used only in `app/`,
`core/`, `model/`, `store/` and `diag/`; there is no import cycle and no React in `model/`. `npm run deps` checks the
layers of this app, the firmware studio and the catalog browser (`@ngfxe/ui-kit/lint/layers`).

## What a person finds

- Home (*All phones*): *Start new*, a card for each model this ngfxe runs; *Phone instances*, every saved phone with its
  *Start*, and *Import phone instance…*; the *Files no phone can run*, where there are any. Its bar opens *Skins* and
  the keyboard map's editor.
- A model's page, in two tabs: *New from flash image* (its *Flash images*, pre-built, built here or imported, each
  with *Start*, and *Import flash image*) and *New from firmware files* (firmware files built into a flash image).
  *Start* opens the *New phone instance* dialog: the phone's name and its settings, then *Start*.
- The phone on its stage, with its menu, status bar, install queue and dialogs.
- *Try it* (`/try/<id>`): a phone made from a pre-built image in one step.
- The installable page, with its service worker.

A phone's DSP runs its own DSP code (LLE, the default) or the stand-in (HLE), each its own core module. The 6230, the
6600 and the 7610 have modules of their own: their models' pages and their phones switch the core to them
(`src/core/family.ts`; the flag `models.early` switches the three off). So has the 9500, still being made, which the flag
`models.next` offers. The address
takes `?core=mock` (the fake phone) or `?core=demo`, `?dsp=hle|lle` and `?try=ID`; the feature flags' parameters are in
[the flags](../../../../docs/reference/flags.md), and each other parameter is documented beside the code that reads it.
Every URL the app makes is relative, so it runs from any folder.

## Running and testing it

- The whole web build: `cargo xtask web`, then `npm run preview` at the repository's root, and
  `http://127.0.0.1:8431/app/`; a PC tool reaches the page's host links through `ngfxe bridge`
  ([PC tools](../../../../docs/guide/running-ngfxe.md#pc-tools)).
- While working on it: `npm ci --ignore-scripts` at the repository's root, then `npm run dev -w @ngfxe/app-ui` and the
  demo core at `?core=demo` (the machine's core needs `cargo xtask web` once).
- The checks: `cargo xtask web-app check` (`npm run check`: TypeScript, ESLint, the CSS lint, Prettier, the dependency
  pins, the layers, the kit's rules, the theme's colours, the unit tests) and `cargo xtask web-app size DIR`
  (the app's script against its budget, `scripts/size.mjs`).
- The unit tests (`npm test`: Vitest, Testing Library, happy-dom) run on the demo core and `@ngfxe/core`'s mock. The
  browser scenes (`test/e2e.mjs`, headless Chrome over `tools/browser/cdp.mjs`, or Firefox) run on the mock, the demo
  core and the machine's core with a real die; `tests/tests/web_app.rs` runs them in the default tier.
  `test/desktop-smoke.mjs`, `test/desktop-e2e.mjs`, `test/desktop-update.mjs` (its own update) and
  `test/desktop-registry.mjs` (a release's, on the public registry) drive the desktop app's web view.
- A running phone's screenshot is emulator output: keep it outside the repository (the README's two screenshots apart).
