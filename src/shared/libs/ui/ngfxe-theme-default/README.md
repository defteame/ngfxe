<!-- SPDX-License-Identifier: MPL-2.0 -->

# @ngfxe/theme-default

Monolith, the app's theme: graphite neutrals with no hue, one signal blue, hairlines instead of shadows (a soft one
under what floats), Geist for every word and Geist Mono for code and section labels; dark first, light and the system's
too. A theme of `@ngfxe/ui-tokens`' contract, and the one every build carries.

| Import | What |
|---|---|
| `@ngfxe/theme-default` | its values for every token of the contract, its hue presets and its fonts (`src/index.ts`) |
| `@ngfxe/theme-default/theme.css` | its stylesheet on the page's root, imported after the kit's styles (generated) |
| `@ngfxe/theme-default/theme.scoped.css` | the same, scoped under `[data-ui-theme="default"]` (generated) |
| `@ngfxe/theme-default/meta` | its id and name, the browser's bars' colours, the stage's default, its fonts' names for the credits (generated) |

The files in `generated/` are written by `npm run gen` in `@ngfxe/ui-tokens`. The tokens and the themes:
[the UI](../../../../../docs/architecture/ui.md#the-tokens).

## Credits

The fonts are [Geist and Geist Mono](https://github.com/vercel/geist-font) by Vercel (OFL-1.1), self-hosted through
`@fontsource-variable/geist` and `@fontsource-variable/geist-mono`: the page serves the font files itself.
