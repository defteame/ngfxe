<!-- SPDX-License-Identifier: MPL-2.0 -->

# @ngfxe/ui-kit

The shared UI kit that the emulator's web app, the firmware studio, the catalog browser and the landing site are built
from: components, patterns and the page frame, the appearance and its provider, the layout model, the registries the
apps' shells read, and the design system's CSS. It builds on `@ngfxe/ui-tokens` and holds no product's content (the
wordmark and the update notice are `@ngfxe/brand`'s); no page imports another page's code.

- `@ngfxe/ui-kit/components/<name>`: the primitives (`button`, `dialog`, `menubar`, `popover`, `tabs`, `toolbar`,
  `tooltip`, …) and the composites (`list`, `segmented`, `meter`, `menu`, `motion`, …), every size a token. The
  settings forms' parts ([forms](../../../../../docs/architecture/ui.md#forms)): `form-row` (`FormRow`, `RowHead`,
  `InfoToggle`, `Caption`, `CheckRow`, `ToggleRow`, `ReadOnlyValue`, `RowHelp`), `form-section`, `section-label`'s
  `SectionHead`, `key-value-list`, `level`, `code-words` and `well`. The overlays', menus' and lists' parts
  ([overlays, menus and lists](../../../../../docs/architecture/ui.md#overlays-menus-and-lists)): `menu-row`, `list`'s
  `RowWords` and `RowIconButton`, `form-field`, `file-pick`, `path-line`, `choice-row` and `table`; a list's filter
  (`search-field`), a field with a prefix letter (`prefix-input`) and a splitter between two panes (`splitter`).
- `@ngfxe/ui-kit/patterns/<name>`: `dialog`, `bottom-sheet`, `command-palette`; `@ngfxe/ui-kit/frame/<name>`:
  `AppFrame`, the page in slots (bars, rail, stage, overlays).
- `@ngfxe/ui-kit/registry`, `layout`, `frame`, `env`, `overlay`, `storage`: commands and their placements; the density,
  the pointers and the orientation; the page's size, boxes and points in its own directions
  ([the frame](../../../../../docs/architecture/ui.md#the-frame)); the environment; the open overlays; guarded page
  storage.
- `@ngfxe/ui-kit/theme`, `ThemeProvider`, `tokens`: the appearance (colour mode, hue, density) and its provider; a
  token's value read back where code needs a number.
- `@ngfxe/ui-kit/styles.css`: Tailwind CSS v4 over the token contract; a page imports it first, then the theme's
  stylesheet (Monolith's, `@ngfxe/theme-default`).
- Every edge, fill, corner and shadow follows one system ([outlines](../../../../../docs/architecture/ui.md#outlines)):
  fields outlined at 3:1, buttons filled with the quiet tint and no line, containers on the hairline, focus by the
  ring alone, a line in the hue only for a state.
- `@ngfxe/ui-kit/lint/*`: the rules the pages' `npm run kit` and the app's `npm run deps` check
  ([the rules](../../../../../docs/architecture/ui.md#the-rules)); `@ngfxe/ui-kit/gallery`: every token, primitive
  and composite in both densities (the app's `?view=kit`).
- `build/notices.ts`: the Vite plugin that writes each page's `THIRD-PARTY-NOTICES.txt`, `LICENSE.txt` and
  `NOTICE.txt`.

## Radix and Base UI

Most primitives are Radix's. The bottom sheet uses Base UI's Drawer, because Radix has no drawer. The popover and the
toolbar use Base UI's too, since the kit already depends on it. `cmdk` (the command palette) brings Radix's dialog with
it. Each family has its own dismissal; `src/outsidePress.ts` gives Radix's menus and Base UI's popover and sheet one
rule for a press outside them.

## Credits

The components in `src/components/` whose headers say so (`alert-dialog`, `badge`, `button`, `card`, `checkbox`,
`command`, `dialog`, `dropdown-menu`, `empty`, `form`, `menubar`, `native-select`, `radio-group`, `sheet`, `sonner`,
`switch`, `tabs`, `tooltip`) and the class helper `cn` (`src/utils.ts`) are adapted from
[shadcn/ui](https://github.com/shadcn-ui/ui)'s new-york-v4 style (MIT, Copyright (c) 2023 shadcn). They build on
Radix's primitives, Base UI's drawer, popover and toolbar, cmdk and sonner, which are dependencies.
