<!-- SPDX-License-Identifier: MPL-2.0 -->

# @ngfxe/ui-tokens

The UI's token contract: every token a theme gives a value to, what it changes with and what it is for; the compiler
that writes a theme out as CSS; and the checks a theme passes (complete, no colour in the chrome, every contrast pair at
its ratio in both modes and under every hue). It depends on no page and no theme; the kit, the themes and the pages'
builds use it by name ([the UI's tokens](../../../../../docs/architecture/ui.md#the-tokens)).

- `src/schema.ts`, `src/theme.ts`: every token by name, with its axis and role; a theme as its package defines it.
- `src/compile.ts`, `src/check.ts`, `src/color.ts`: a theme's CSS on the root or scoped under `[data-ui-theme]`, the
  kit's contract for Tailwind, the token names, and the desktop windows' background colour as Rust; the checks; the
  colour arithmetic (OKLCH, OKLab, sRGB, `color-mix`).
- `src/gen.ts`: `npm run gen` writes `generated/` here and in each theme's package, and the desktop programs'
  `ground.rs`, refusing a theme while a check fails; `npm run check` runs it with `--check`.
- `src/vite.ts`: the themes a page's build carries (`NGFXE_UI_THEMES`): Monolith (`@ngfxe/theme-default`) alone, unless
  `cargo xtask web build --themes all` asks for every theme.
- `test/snapshot.mjs`, `test/shapes.mjs`: a page's computed tokens compared between two builds; a release build's shape
  held to a development build's.

A theme's package is `src/shared/libs/ui/ngfxe-theme-<id>`: its definition in `src/index.ts`, its fonts' packages its
dependencies.
