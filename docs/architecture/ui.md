<!-- SPDX-License-Identifier: MPL-2.0 -->

# The UI: one design system, two densities

This page covers the design system the apps' pages share: how the web app, the desktop app's page and the firmware
studio are drawn. It is for contributors who work on those pages.

[The apps](apps.md) covers how the programs are built over the emulator. [The palette's reference](palette.md) has the
numbers the theme checks hold.

One kit (`@ngfxe/ui-kit`, `src/shared/libs/ui/ngfxe-ui-kit`) serves both a desktop with a fine pointer and a phone
under a finger. So a change to a component, a style or a command is made once and is right on both.

Platform differences live in three places only:

- the kit's layout adapter;
- its responsive presentation components;
- the app's shells (with an environment module that asks what the device can do: its display mode, reduced motion, a
  touch screen).

The theme is Monolith (`@ngfxe/theme-default`): graphite neutrals with no hue, one signal blue, hairlines in place of
shadows (only what floats, a chosen thumb and a switch's knob keep a soft one), and the
[Geist](https://vercel.com/font) fonts.

On this page:

- [The layers](#the-layers) and [the densities](#the-densities)
- [The tokens](#the-tokens), [the palette](#the-palette), [outlines](#outlines), [the themes](#the-themes) and
  [the type](#the-type)
- [Forms](#forms), and [overlays, menus and lists](#overlays-menus-and-lists)
- [Why this approach](#why-this-approach)
- [The shells](#the-shells) of the running phone's page
- [The rules](#the-rules), and [how to add](#how-to-add) a component, a token, a command and more

## The layers

Each layer takes only from the layers below it. No package imports an app, and the apps stand apart. The emulator's
app, the firmware studio, the catalog browser and the landing site never import each other.

What two apps need and is no ngfxe content (the frame, the palette, menus, sheets) is the kit's. The kit holds no ngfxe
content (no words, links or name of its own).

The layer lint (`@ngfxe/ui-kit/lint/layers`, the app's `npm run deps`) holds the apps apart and the kit's tiers in
order.

| Layer | Where | What |
|---|---|---|
| tokens | `@ngfxe/ui-tokens` (the schema, the compiler, the checks); a theme's values in `@ngfxe/theme-<id>` | colours, type, sizes, radii, motion, elevation, states; the modes, the densities, the hues |
| primitives | the kit's `src/components/`: [shadcn/ui](https://ui.shadcn.com)'s components over [Radix](https://www.radix-ui.com), adapted; the bottom sheet over [Base UI](https://base-ui.com)'s Drawer (Radix has no drawer), and the popover and the toolbar over Base UI's too, as the kit already depends on it | Button, Input, Switch, Tabs, Tooltip, Dialog, Sheet, DropdownMenu, Menubar, Command, the Toaster … |
| composites | the kit's `src/components/` | SectionLabel and SectionHead, Segmented, RadioCards, [the forms' parts](#forms) (FormRow, FormSection, KeyValueList), List and its rows, Tile, PanelHeader, Meter, Level, FormField, FilePick, ChoiceRow, Table, Empty … |
| presentation | the kit's `Menu`, `Tip`, `Dialog`, `BottomSheet`, `Toaster` | one API, drawn as the device's own: a dropdown or an action sheet, a tooltip or nothing, a centred dialog or a bottom sheet |
| frame | the kit's `src/frame/AppFrame.tsx`; the app's shells and its stage (`features/phone/stage/StageArea.tsx`) | the page in slots: the bars, a rail and a panel, the stage, overlays |
| layout | the kit's `src/layout.ts`, `src/frame.ts`, `src/env.ts`, `src/overlay.ts`; the app's `shared/layout/` | [the page's frame](#the-frame), the layout model (`useLayout()`: the density, the pointers, a phone-shaped window, the orientation), `usePresentation()`, `DensityScope`; the app's `shellLayout()` and `ShellProvider` |
| brand | `@ngfxe/brand` | what every ngfxe page shows alike: the wordmark, the desktop programs' update notice, the appearance's controls, and the project's addresses (`project.ts`). The project's links in a bar are the app's and the site's; the firmware studio and the catalog browser are tools, and name the project in About (the studio's) and Licences (the catalog's) |
| previews | `@ngfxe/preview` | a phone's file in words and pictures: its kind, badges, facts, thumbnail and preview, the same in the app's Phone content and wherever else a file is shown |
| registries | the app's `features/phone/registry/` | headless: the running phone's sections and commands, each registered once with the placements it feeds (`itemsFor(placement, ctx)`) |
| shells | the app's `features/phone/shell/` | the running phone's three shells (desktop, tablet, phone): the one place the layout is chosen |
| features | the app's `features/` | pages, sections and the shells' parts, built of kit components and layout classes only |

### The gallery

The kit's `src/gallery/Gallery.tsx` draws every token, primitive, composite and presentation in every state, both
densities side by side. The app shows it at `?view=kit` on the demo core (`?core=demo&view=kit`). The end-to-end shots
capture it, so drift is seen.

## The densities

| Density | Where | The controls |
|---|---|---|
| compact | a fine pointer is present (`any-pointer: fine`) and the window is 1,024 px wide or more: desktops, laptops, a tablet with a trackpad | body 13/20, controls 28/32/36, icons 16, a 44 px hit area where a finger can touch too |
| comfortable | otherwise: phones, tablets, narrow windows | body 16/22 (iOS zooms a field under 16), controls 40/44/48 with a 44 px hit area, icons 20 |

The density is decided in CSS, before the first paint. The theme's stylesheet holds the comfortable values on the root,
and one `@media (any-pointer: fine) and (min-width: 1024px)` block swaps the compact ones in. A second block gives a
touch laptop its 44 px hit areas back. The page's content security policy runs no inline script, so nothing else could
decide before the paint.

A subtree can force one with `data-density`, and `DensityScope` makes the kit's components and overlays agree with it.
A development build also lets a person choose one for the device. `useLayout()` reads the same queries for what CSS
cannot do: which presentation, which shell.

Density sizes controls and type, never a page's rhythm. The pages' own tokens (`--spacing-page-*`, `--spacing-grid-*`,
`--text-page-title` …) are the same in both densities. Under 640 px only the page's padding and its pictures shrink.

## The tokens

The tokens are the contract. A token is named once, in `@ngfxe/ui-tokens`'s schema (`src/schema.ts`), with:

- its group;
- what it changes with: the colour mode, the density, a narrow window, reduced motion;
- for a colour, its role.

A theme package (`@ngfxe/theme-<id>`, `src/index.ts`) gives every token a value, and its fonts. A token with a default
in the contract may be left out.

The compiler (`npm run gen` in `@ngfxe/ui-tokens`) writes:

- `generated/theme.css`, the theme on the root, which the web app, the firmware studio, the catalog browser and the
  landing site import after the kit's stylesheet;
- `theme.scoped.css`, the same under `[data-ui-theme="<id>"]`;
- `meta.ts`, the theme's facts (the browser's bars' colours, the stage a phone shows by default, its fonts' names,
  which the credits list);
- `generated/contract.css`, each Tailwind name mapped to its variable with no value, so `bg-card` or `text-body` reads
  the theme on the page;
- `generated/names.ts`, the class helper's groups.

Every mode, density and hue block is generated, none written by hand.

The checks refuse a theme with:

- a value missing;
- any colour in the chrome (a surface, text, line, fill or overlay with any chroma: colour belongs to the marks alone,
  the primary action, focus, the selection, links and status marks);
- words under 4.5:1, or a field's edge, the faint level, the selection's line or a quiet state's mark under 3:1, each
  on every surface it stands on, under every hue (a translucent colour laid over its ground as the browser draws it).

### Dark first

Every surface is dark with nothing chosen, whatever the system's mode, from its first frame on:

- the web app;
- the access-link page;
- the try pages;
- the firmware studio;
- the catalog browser;
- the landing site;
- the core's demo;
- the build's root page;
- the desktop programs' windows (their ground and title bar before the page loads);
- the manifest's and the bars' colours.

Each page says so in its HTML before any script runs: a dark `color-scheme`; `data-mode="dark"` too on the web app, the
access-link page, the firmware studio, the catalog browser and the landing site; a dark `theme-color` on the web app
alone. A script before the first frame lays a choice the browser keeps over it.

The system's mode is a choice, *System*, never a default. When it is chosen, a page follows the system and changes with
it as it changes. A page is light only where the light mode, or *System* on a light system, was chosen.

`tools/browser/dark-first.mjs` holds a build to this. It checks every surface in an empty profile under a light system,
scripts off and on, and *System* chosen where a page reads it (light, then dark as the system turns).

A native dialog a desktop program opens (a file picker, a message box) is the system's own and takes the system's look.
The program's own dialogs are pages.

### The theme on the page

The page's `<html>` carries:

- `data-mode`, dark where none was chosen, before the first frame;
- a chosen `data-hue` and `data-density`;
- in a development build, `data-ui-theme`.

The kit's `ThemeProvider` puts them there and keeps the choices.

Code never copies a value. It reads one (`@ngfxe/ui-kit/tokens`: `readToken`, `tokenPx`, `tokenMs`), read again when the
theme, mode, hue, density or a media condition changes.

What must be fixed before the page runs (the bars' colours in `index.html` and the manifest, the desktop windows'
ground) is generated from the theme. The computed-token snapshot (`@ngfxe/ui-tokens`'s `test/snapshot.mjs`) holds a
change of the token machinery to no change on the page.

### Monolith's values

By group:

- Colour ([the palette](#the-palette)):
  - one neutral scale: sunken, page, raised, floating; the hairline, the floating edge, the strong line, the control
    edge; secondary words and words;
  - the steps laid over a ground (the quiet tint, hover and pressed): the words' colour, a little of it, so the same
    step on every surface;
  - one accent (a primary action, focus, on and checked: never navigation) with the selection's tint and line;
  - one grey for the section or page a menu shows and a tree's chosen row (`--nav-current`);
  - three tones of one lightness;
  - one scrim.

  Dark shows its elevation. [The outlines](#outlines) say which role takes which.
- Surfaces: a surface that needs firmer words and lines declares them again for what stands on it (the kit's
  `data-surface`; the contract's `SURFACES`). The running phone's menu well declares its secondary words, faint level
  and selection's line (`--menu-muted`, `--menu-faint`, `--menu-selected-border`). It also declares its controls'
  surface (`--menu-control`, as its `--card`). The stage declares its faint level. The checks hold every pair the page
  holds on these grounds too.
- Type: [the roles](#the-type) below.
- Sizes: `--spacing-control-sm`, `-control`, `-control-lg`, `-card`, `-input`, the icons', the rows', `-hit` (and
  `-hit-text`, an inline link's band: 13 px under a finger). An icon's stroke is at 1.5 ([lucide](https://lucide.dev)'s
  icons).
- Forms and panels:
  - a settings row's label column `--spacing-form-label` (10 · 12 rem) and a choice's width `--spacing-field`
    (18 rem) in two columns, its rows `--spacing-form-gap` apart (16 · 20 px);
  - a text-first control's lead `--spacing-field-lead` (6 · 11 px: its first line on a field's);
  - a panel's head and the rail's block beside it `--panel-head` (the large control's height).
- Radii 3 · 4 · 6 · 10 px (`--radius: .375rem`): badges and keys, controls, cards and menus, dialogs and sheets.
- Motion: `--dur-fast` 100 ms (a colour), `--dur` 160 (a press), `--dur-panel` 200 in and 150 out. All are 0 under
  reduced motion.
- States, in one vocabulary:
  - hover (`hover:`, kept to a pointer that hovers);
  - `pressed:` (set on pointer down, so a tap shows at once);
  - `busy:`;
  - disabled at 50 % opacity;
  - one focus ring (2 px wide, one line: on a control's edge, apart from a fill in its hue or from bare words, or
    inside a row);
  - `aria-pressed` or `data-state` for a choice.
- The section label: every section's label on every page, and a menu's group heading, is the kit's `SectionLabel`. It
  is Geist Mono in capitals, letter-spaced, at the label's size. Its words are written in sentence case (the capitals
  are the style's, so a screen reader reads words). Sections are told apart by room, not by a bigger label.

## The palette

One accent on calm neutrals. Colour says something or nothing at all.

The values are the theme's (`src/shared/libs/ui/ngfxe-theme-default/src/index.ts`). Every number below is held by the
token checks (`@ngfxe/ui-tokens`'s `check.ts`). Each is written out with its ratio in
[the palette's reference](palette.md), generated from the theme, so the page and the checks cannot disagree.

What it follows, and from where:

- One perceptual ramp of neutrals, each step one job (Radix Colors' scales). It is built in OKLCH with no hue, the same
  ramp in both modes. Light and dark are designed as a pair rather than inverted. In the dark the surfaces rise lighter
  with their elevation. In the light the raised and floating surfaces are white over a near-white page, set apart by
  their edge and shadow. The dark is not black (the page is 0.165) and its words are not white (0.91).
- States as layers of the words' colour laid over whatever a control rests on (Material 3's state layers). It is the
  same step on the page, a card, a dialog, the well, so a state looks the same everywhere.
- One focus ring, 2 px in the accent, on the control's edge (Apple's focus ring, Primer's outline), never beside its
  own line.
- Contrast as WCAG 2.2 has it: words 4.5:1 on their real ground (3:1 large), a control's edge, a chosen line and the
  focus ring 3:1.
- Nothing by hue alone:
  - a chosen thing also has its line and its words' weight or its filled check;
  - a destructive one, its words;
  - focus, its ring's shape;
  - an error, its words beside the red.

### The neutral scale

| Step | Its job | Light | Dark |
|---|---|---|---|
| sunken | the running phone's menu well, the stage floor in the dark | 0.935 | 0.11 |
| page | the page, the bars | 0.985 | 0.165 |
| raised | a card, a control on the well | 1 | 0.2 |
| floating | a menu, a popover, a tooltip, a dialog, a sheet | 1 | 0.235 |
| hairline | a divider, a container's or a card's edge (`--border`) | 0.92 | 0.27 |
| edge | a floating surface's edge, the hairline at 2x (`--edge`), a card's edge under the pointer (`--card-edge-hover`) | 0.88 | 0.31 |
| strong | a line tab's line under the pointer, a sheet's grip (`--edge-hover`) | 0.83 | 0.37 |
| control | a field's and a check's edge, a faint mark (`--input`, `--faint-foreground`), 3:1 | 0.6 | 0.53 |
| secondary | secondary words (`--muted-foreground`), 4.5:1, the well's tint and a badge on a lit row included | 0.49 | 0.68 |
| words | the words (`--foreground`) | 0.2 | 0.91 |

Every other neutral is the words' colour laid over its ground: the quiet tint (5 % light, 7 % dark) a secondary button
and a track take, the hover and pressed steps, and in the dark a chosen thumb. In light a chosen thumb is the raised
step. A cluster floating over the stage takes the raised step at 90 % (`--glass`), a little of the stage showing
through. No other opaque grey exists but these:

- the light stage (0.95);
- in the dark, a switch's knob when off (0.95) and the ground behind a catalog product's photo (0.86);
- the words on the live mark, on the light's destructive fill and on its primary (0.99; under graphite the primary's
  words are the page's 0.985);
- the skin editor's marks, the same in both modes: their dark and light rims (0.16, 0.98) and the frame's outline
  (0.86).

The menu's well and its controls, the studio's die map and the dark stage take steps of the scale.

### The accent and the tones

The accent is the person's hue preset (blue by default), one per mode, and nothing else in the chrome has colour. A
chosen thing takes the accent's tint (7 % light, 15 % dark, `--selected`; on a card `--selected-card`). It also takes
the accent's line (70 to 75 %, `--selected-border`, 3:1).

A chosen card in a dialog, a sheet or a popover takes a token of its own, `--selected-popover`: the accent mixed into
that surface's fill, 7 % in light and 10 % in dark. The dark share is smaller than a card's 15 % because that fill is
lighter: at 15 % the card's secondary words would fall under 4.5:1 in three of the accents.

Navigation takes no accent. The running phone's side menu marks the section it shows with a grey (`--nav-current`: the
words' colour at 12 % in light and 16 % in dark, 1.28:1 and 1.46:1 on the page). That section's icon is in the text's
colour, the others in the secondary words' colour. A bar's link to the page shown takes the same grey. A line tab, the
menu's tabs on a phone included, takes a line in the text's colour.

A tree says where one is too. The firmware studio's explorer and the skin editor's structure mark the chosen row with
the same grey and no line. All its words are in the text's colour, as secondary words would fall under 4.5:1 on it, and
its tags keep the page's ground under their tint for the same reason. In the skin editor a bar in the text's colour
marks the look and the view the canvas shows. The lists that show the same choice do as the trees: the studio's files
and records, the skin editor's findings.

The tones share one lightness a mode (0.48 light, 0.74 dark). Each takes as much chroma as its hue reaches there (nine
tenths of it: red, green and amber alike). So none shouts over another.

Each tone derives its variants the same way:

- its tint 12 % (`--destructive-tint`, `--success-tint`, `--warning-tint`, `--primary-tint`);
- its quiet line 30 % (`-edge`);
- its words the tone itself, 4.5:1 on every surface and on its own tint.

Informing is the accent's tone.

### States

Each state is defined once, in the tokens and the kit's recipes (`interactive`, `cardButton`, the components), and
looks the same on every control:

| State | Drawn as | Without colour |
|---|---|---|
| rest | the tier's fill and edge (Outlines) | |
| hover | one step over what it rests on, 1.12 to 1.18:1 in both modes (`--hover` on a row, `--card-hover` on a card's own fill, `--tint-hover` for the tint, `--track-hover` over a segment's or a tab's track, a filled action's own words laid over its fill, a chosen check's or radio's and a slider's thumb the primary's step); a card's edge a step up; an invalid field or check keeps its red edge, a chosen one its edge in the hue | the pointer's own change |
| pressed | one step past the hover's (1.16 to 1.3:1), set on pointer down, on every control (a segment or tab its track's, a check or switch its fill's, a words-only control its words in the text's colour); a step laid over a tint never stacks past the band | |
| selected, checked, on | the accent's tint and its 3:1 line; a check or radio filled in the accent | the line; a check's mark, a radio's dot; a tab's or segment's thumb and stronger words |
| selected under the pointer | the selection stays: the hover step is laid over it, never in its place | |
| current (a section, a page, a tree's row, a tab, a segment) | never the accent: in a menu and in a tree the grey fill (`--nav-current`) with no line, its icon and words in the text's colour beside the others' secondary; on a track the thumb; a line tab's line in the text's colour | the fill's, the thumb's or the line's shape; the stronger words |
| focus | the 2 px accent ring on the edge (Outlines) | the ring's shape |
| disabled | 50 % (`--opacity-disabled`), its words 3:1 or more, its reason in sight and at full strength (a row's or a tile's note is never dimmed with it: `dim-off`); a filled action (primary, destructive) the quiet tint and the secondary words instead, its hue gone | dimmed with its words |
| invalid | a field's and a check's edge, and its ring, in the destructive colour, its words beside it | the words |
| read only | the value as words, no edge (`ReadOnlyValue`) | no control drawn |

The steps are translucent so they are the same on every ground. The secondary words keep 4.5:1 on the pressed step over
a dialog, the darkest case. In the dark the menu's well, darker than the page, takes a little more of the words
(`--menu-hover`) to the same 1.15:1. In the light `--menu-hover` is `--hover`, the page's step.

### Selection

Selected text (`::selection`) and the skin editor's chosen area take one colour, `--selection`. It is the editor's blue
(`--edit-point`) at 28 %, the same in every hue, as the editor's marks are. So a selection never looks like an orange
handle under an amber accent.

## Outlines

One system for every edge, fill, corner and shadow, drawn by the kit. A page adds none of its own.

| What | Its edge | Its fill |
|---|---|---|
| A surface: the page, a bar, a panel, the well, a dialog's body | none; a divider (`--border`) where two meet | its own ground |
| A container: a card, a list, a callout, a code block, an empty row | the hairline, `--border` | the card's, or the tint |
| A clickable card: a choice row, a tile, a radio card, a page's card (`cardButton`) | the hairline; one step up under the pointer, no more than its fill's (`--card-edge-hover`) | the card's; the hover step laid over it (`overlay-card-hover`), more while held |
| A floating surface (`surface`'s `FLOATING`, `MODAL`): a menu, a popover, a tooltip, a toast, a chip over the stage; a dialog, a sheet, the drop target | `--edge` | the popover's |
| A field: an input, a select, a check box, a radio button | the field's edge, `--input` (3:1); under the pointer while valid a step up no more than its fill's (`--input-hover`), a check's or a radio's while empty to the secondary words (their only hover) (an invalid one keeps its red edge, a chosen one its edge in the hue) | none: its surface's; the hover step laid over it under the pointer; a chosen check or radio its fill in the hue, the primary's step under the pointer |
| A button: secondary (`outline` is its other name), a cluster or a toolbar group in a row, the palette's hint | none | `--tint`; `--tint-hover`, `--tint-pressed` |
| A filled action: primary, destructive, a soft destructive | none | its hue; its own words' colour laid over it under the pointer and more while held (`--primary-hover`, `--primary-pressed`, `--destructive-hover`, `--destructive-pressed`), the soft one's tint a step up (`--destructive-tint-hover`) |
| A ghost button, a row that goes somewhere (`Rows`, `RowButton`), a menu's or the palette's item | none | none; the hover step under the pointer (`overlay-hover`, `--hover`); a menu's highlighted item `--hover` with the ring inside it, the palette's chosen row too |
| A choice in a track: a segment (a stepper's choices too; where several may be on, each with its mark), a tab | none | the thumb (`--thumb`, `--shadow-thumb`) on the tinted track; one not chosen, the track's hover step (`--track-hover`) under the pointer; a line tab's line `--edge-hover`, the chosen one's `--foreground` |
| The section or page shown: the side menu's icon, a bar's link; a tree's chosen row | none | `--nav-current`; the hover step laid over it under the pointer |
| A state: a toggle on, a tile on, a recommended choice, a chosen radio card | the selection's line, `--selected-border` | `--selected`; on a card `--selected-card` |
| A tone: a callout, a badge's edge, a choice that loses something | the tone at 30 % | the tone at 12 % |
| Focus | one line, the ring (`--ring`, 2 px, 3:1): on the control's edge, over its own line (`--focus-offset`); apart from a fill in its hue (a button's, a chosen check's, radio's or switch's, a slider's thumb, round its rim) or from bare words (`--focus-offset-apart`); on a link's words' edge where brackets stand beside them; on an empty check's, radio's and switch's edge; inside a row, a segment, a tab, a tile, a cluster's part | none |

- A button never takes a line and a fill at once.
- Two buttons that look like one, an action and the chevron of its other choices (`split`), meet square with a hairline
  between them.
- A line in the hue carries a state (on, chosen, recommended), never decoration. A chosen segment has none,
  its thumb and brighter words saying it.
- No dashes at rest. A drop zone is the empty row's box, its line in the hue only while files are over it.
- Corners:
  - 3 px, `rounded-sm`: a badge, a key, a thumb, a menu's item;
  - 4 px, `rounded-md`: a box a control tall or less (a button, a field, a track, a cluster);
  - 6 px, `rounded-lg`: a card, a container, a menu, a popover, a tooltip, a toast;
  - 10 px, `rounded-xl`: a dialog or a sheet.
- Shadows: none on a card, and one on a control: `--shadow-thumb`, under a chosen thumb and a switch's knob. What
  floats takes the menu's shadow where it is anchored
  (`--shadow-menu`) and the overlay's where it is modal (`--shadow-overlay`). `--shadow-float` and `--shadow-sheet`
  hold the same two.
- A sheet, the bottom sheet too, is one recipe: the popover's fill, `--edge` on its open sides, the overlay's shadow.
- Lines inside a page: a bar or a rail draws an inset hairline on its side (`hairline-b`, `hairline-t`, `hairline-l`,
  `hairline-r`; half a pixel on a dense screen). A page's own rows are one list with a line between them (`List`, a
  `ul` as `List asChild` with `LIST_ROW_LINE`), never a card each. Parts of a page part on a `Separator`.
- A colour is shown as a `Swatch`, a ring of the words inside. Progress is shown as `Progress`, or a 2 px line on a
  row's foot (`edge`). A picture in a row takes 4 px, a card's 6 px.
- Disabled: `--opacity-disabled`, once. Invalid: a field's or a check's edge in the destructive colour. A button has
  none.
- A slider is drawn the same under every pointer: a 6 px track filled in the hue, the hue's thumb, a step under the
  pointer and while held (`--primary-hover`, `--primary-pressed`).

### Focus

Focus is one line. The ring lies on a control's edge and covers its own line (a field's, a box's, a card's, a
toggle's), so the two never show side by side. An empty check box, radio or switch takes it on its edge, over its grey
line.

Filled in the ring's hue (a chosen check or radio, a switch that is on, a slider's thumb), a control takes it apart, the
ground between, as a primary button's fill does. On the fill the ring would only grow the mark a pixel, a focus no one
sees. With no grey edge of its own, a filled control still shows one line (the slider's thumb its rim the ground
between).

The ring stands apart, the ground between, only from:

- a fill in its own hue (a primary or destructive button, a chosen check, radio or switch, a slider's thumb, a
  finding's badge);
- a link's words;
- bare words or a glyph with no edge of their own (a form section's head, a plain disclosure, an info toggle, a
  sortable column's head).

So it never touches them. Where a list's edge would cut it, it stands inside.

A link with brackets or other marks right beside its words, as in "(pull request #110)", takes it on its words' edge
instead (`TextLink`'s `ring="edge"`), so it never paints over them.

Escape in a search field clears its words first, and only the next one closes what the field stands in. A step of a size
or a zoom that can go no further is grey and does nothing, and keeps the keyboard.

A search field's clear button lays its ring over the field's own edge where they meet. An invalid field's ring is the
destructive colour.

Text fields show it under a mouse too, and every other control under the keyboard alone (a select picked with the
pointer shows none, though the browser would draw it):

- a dialog or a sheet a pointer opened takes the focus itself (no ring) unless its first control is a text field;
- a menu's or the palette's row the pointer moved to shows its highlight alone, and its ring once a key moves it.

In `open-focus.ts`'s `data-input`, a mouse's move says the pointer, a key the keyboard.

### Hover and pressed

Hover is one tier: one step over what a control rests on, 1.12 to 1.18:1 in both modes on every surface (the numbers
are [the palette's](#states)). It is quieter than a state, never a line in the hue, and laid over a control's own fill
so a chosen one stays chosen.

By control:

- a card: on its own fill, its edge one step up and no more (`--card-edge-hover`), so a hovered card reads calm;
- a row, a ghost button, a menu's or the palette's item: on the ground under them;
- a segment or tab not chosen: over its track (`--track-hover`; in the dark a little less of the words, since the
  track's tint lies under it);
- a secondary button: the tint's next step;
- a field: its fill's step and its edge one step up (`--input-hover`), an invalid one its red edge kept;
- a check box or radio: while empty, its edge to the secondary words; chosen, its fill the primary's step, its edge in
  the hue kept;
- a slider's thumb: the primary's step;
- a chip: its edge.

Pressed is one step more, at least 1.08:1 past the hover on every control (`--pressed` and each fill's held step), so a
click under a mouse shows.

A skin's keys are the one exception. They keep the skin's own highlight (`Face.module.css`), its line in the hue
included.

## The themes

A theme is a package of values for the token contract. Monolith (`@ngfxe/theme-default`) is the one theme. Every build
carries it, and there is no other.

One switch, `NGFXE_UI_THEMES`, gives a page's build one of two shapes from one pipeline:

| Shape | What the page carries |
|---|---|
| `default` (a release's, a desktop build's, dev's site's, the development server's unless asked) | Monolith compiled into the page's stylesheet, its fonts' licences in the page's notices |
| `all` (a development build's) | the same page and one script tag, the loader's, which marks it a development build (the density choice in the Settings menu); a theme package beside the default would be laid in `themes/<id>/`, and there is none |

The web app's, the firmware studio's and the landing site's Vite configurations list `@ngfxe/ui-tokens`'s plugin
(`src/vite.ts`), which reads the switch. Unset, it is `default`, on the development server as in a build. Every theme is
asked for by name (`NGFXE_UI_THEMES=all`). The shot matrix and compare.mjs can ask it of their own dev servers. The
catalog browser builds Monolith alone, with no plugin, and the core's demo imports no theme.

`cargo xtask web build --themes default|all` sets it for the pages' builds (`default` unless asked).

The plugin writes the development shape's files after the page's bundle, so every other file is the release's byte for
byte. `@ngfxe/ui-tokens`'s `test/shapes.mjs` holds two builds to that:

- the gate's `web-themes` row before landing, where the UI's closure moved;
- dev's workflow after a push.

The app's diagnostics collector (`build/diag.ts`) has a switch of its own, `NGFXE_UI_DIAG`:

- `on` (`cargo xtask web build --diag`) puts it beside the app's page in either shape;
- unset, the development server and the development shape carry it, and a release's build does not.

The loader (`themes/loader.<hash>.js`) is a script of its own that imports nothing. It registers the build's themes
through the kit's hook (`globalThis.__ngfxeThemes`: ids, names, stage defaults, fonts' names and `load(id)`) before the
page's own script runs.

A page without the hook (a release's, a desktop build's, dev's site's, the development server's unasked) is not a
development build, and its Settings menu offers no density. The size budgets (`npm run size`) are a release's.

A release never builds the app itself. It ships the `--themes default` build (`app-build`) that dev's workflow made for
that app (`deploy/release/dev-build.mjs`).

Over that build's modules (`cargo xtask web pages`, each module held to the build's manifest by its SHA-256), dev's
workflow makes:

- the development shape, which the shapes check holds to it and nothing deploys;
- dev's site's build: the same in the release's theme with the diagnostics collector (`--themes default --diag`), its
  deployed modules the release build's byte for byte (`cargo xtask web same-modules`).

## The type

Geist is for every word, and Geist Mono for code and a section's label. Both are self-hosted (Geist's Latin and Latin
Extended files, Geist Mono's Latin file; OFL-1.1).

A role is a size token with its own line height, a weight, a face and, for a title, a tracking. It is written as the
classes below and nothing else (the kit's rules hold it). Sizes are compact, then comfortable. A page's title keeps one
size.

| Role | Classes | Size / line | Weight |
|---|---|---|---|
| page title | `font-heading text-page-title font-semibold tracking-tight` | 22/28 | 600 |
| card title (Home's models, the skins) | `font-heading text-card-title font-semibold tracking-tight` | 17/24 · 20/28 | 600 |
| title (a dialog's, a sheet's, a panel's) | `font-heading text-title font-semibold tracking-tight` | 15/22 · 20/28 | 600 |
| section title (a heading in a dialog) | `font-heading text-section-title font-semibold` | 14/20 · 18/24 | 600 |
| body | `text-body` | 13/20 · 16/22 | 400 |
| label (a field's) | the kit's `Label`: `text-body text-muted-foreground` | 13/20 · 16/22 | 400 |
| sub-label (a control's own label inside a row) | `Label size="note"` | 12/16 · 13/18 | 400 |
| emphasis (a word stressed in a line) | `font-medium` | the line's | 450 |
| control (a button's, a tab's, a menu item's words) | the kit's controls: `font-control` | 13/20 · 16/22 | 400 |
| strong (what stands out among its peers: a row's title, a chosen option's) | `font-strong` | 13/20 · 16/22 | 500 |
| field (what is typed) | the kit's fields: `text-field` | 13/20 · 16/22 | 400 |
| note (a row's second line, the status) | `text-note` | 12/16 · 13/18 | 400 |
| meter (a figure that changes) | `text-note font-medium tabular-nums` | 12/16 · 13/18 | 450 |
| micro (a badge's, a key's, a tooltip's words) | `text-micro` | 11/16 · 12/16 | 400 |
| code (a path, a file's name, a log, a flag) | `font-mono text-note` | 12/16 · 13/18 | 400 |
| section label | `SectionLabel`; the kit's menus | 11/16 · 12/16 | 400 |

Each weight has one job:

- 400: the text, a field's label and a control's words;
- 450: an emphasis;
- 500: what stands out among its peers;
- 600: a heading (always with `font-heading`).

An option's own words (a check's, a switch's, a radio card's) are in the text's colour, a field's label in the
secondary words'.

There is no italic. An emphasis is upright at 450, and the page never synthesises a slant
(`font-synthesis-style: none`).

The drawn phone's lettering has a face of its own (`--font-drawn`, the text's unless the theme gives one).

## Forms

Every settings form (New phone, Configure, the running phone's *Configuration*, the stage's controls) is built of one
row. That row is the kit's `FormRow` (`form-row.tsx`): two columns at most, what it is | what you set. The media's
controls take its head alone (`RowHead`), each over its control.

- Layout. Two columns where the form's container is 32 rem or wider (`@lg`). There the label column is
  `--spacing-form-label`, and the label's first line is level with the control's first line. Narrower (the side panel,
  the drawer, the phone's sheet), it stacks: the label's line, then the control 6 px under it.
- The label's line (`RowHead`): the field's label, an ⓘ (`InfoToggle`) joined to its last word that shows the row's
  help (`RowHelp`), and a `Caption`. The ⓘ stands beside the label, never in it, so the control's name is the label
  alone. Its hit area reaches 44 px without making the line taller.
- A caption marks the exception: *On restart* on a running phone, *Waiting for restart* (the warning's colour) for a
  change waiting, *Can't change later* in New phone. What applies at once has no mark, *On restart* shows only where a
  phone runs, and there is no legend. The control's `aria-describedby` names its caption.
- First lines. A field (an input, a select, a segmented control at `size="field"`, a button) centres its text in its
  height. A control led by words (`CheckRow`, `ReadOnlyValue`, a radio card) carries `--spacing-field-lead`. So its
  first line stands where a field's text does, and one line of it is a field's height. Checks one under another stand
  at that pitch.
- One control per job:
  - a segmented control for two to four short words;
  - radio cards where each choice needs a line;
  - `CheckRow` for an option of the phone, and for a plug before it runs;
  - `ToggleRow` for a state that flips now (stacked only);
  - a select for more than four choices or long words.

  In two columns a choice is `--spacing-field` wide (`width="field"`). Stacked, every control takes the column.
- Sections. `FormSection`:
  - a hairline between sections;
  - a head with its label at the rows' edge, a changed mark, the closed section's values and the chevron last (the
    values on a line of their own under a finger or under 24 rem);
  - rows `--spacing-form-gap` apart.

  A page's and a menu's sections head with `SectionHead`: the label and the section's actions, one band a small
  control tall with or without them. The actions are ghost buttons, the last drawn back to the edge of what the section
  holds (`pull="end"`). A page's section stands 8 px over what it holds, a menu's group 4 px.
- Facts. `KeyValueList`: names in the secondary words' colour, values in the text's, figures tabular, the code's face
  for a literal alone. Under 32 rem, where a form stacks, each name stands over its value, so facts beside a form or in
  a panel keep its one rhythm. `layout="form"` lines the values up with a form's controls. Lists in one
  `KeyValueGrid` share their name column.
- States:
  - a thing's state is a tinted `Badge` after its title;
  - a live status in a bar or a head is a `StatusDot` and its word;
  - an option's kind is a `Caption`;
  - something waiting takes the warning's colour, something wrong the destructive's.

  A note is never in the destructive's colour.
- Alignment:
  - a ghost button at the start of a text column draws back by its padding (`pull="start"`), so its icon stands on the
    text's edge;
  - a small button in a line of text keeps the line's height (`flush`);
  - a link in text takes `--spacing-hit-text` above and below (`TextLink`);
  - a small item in a bar reaches a target's height only where a finger can touch (`interactive({ hit: "item" })`).
- The well. The running phone's menu stands on the kit's well surface (`data-surface="well"`, as the kit's `Well` sets
  it): its own ground, firmer secondary words and lines, and its controls on `--menu-control`.

## Overlays, menus and lists

One of each, all the kit's: the dialog frame, the menu spec, the list row, and a dialog's fields and the table.

### The dialog frame

The dialog frame (`components/dialog.tsx`, `layout="sections"`) has a head, a body that alone scrolls and a foot. The
pattern `Dialog` and the sheets' `SheetHeader`, `SheetBody`, `SheetFooter` draw it too.

Each part is edge to edge with its own padding: the head 20 px from the top, the foot 16 px above the end, the page's
gutter (`--spacing-pad`) at phone width.

A hairline lies under the head and over the foot only while the body scrolls (`snug-scroll`'s `data-overflow`). A head
with no body draws none, its floating edge its one line.

The body's end padding is the largest hit band its last row can carry, so nothing at its end makes it scroll. A
scrolling body's edge fades keep the keyboard's focus clear of them (their scroll padding).

The foot holds a secondary action at its start, then the dismiss and the one primary. The start's words are the
secondary colour. A button there keeps its own.

On an upright phone the foot stacks:

- the primary on top;
- every button the column's width;
- the start's action under them;
- a disabled primary's reason over that primary.

They are written in that order, so the keyboard meets them top to bottom (a page's fragment foot turned the same). A
`pair` (an editor's Cancel and Save, in a dialog or a sheet) stays one row. On a phone turned on its side every foot is
one row, its buttons sharing the width.

Sizes run `small`, `default`, `question`, `wide`, `form`, `reading` and `code`. Each has its width on a phone turned on
its side too, capped by the window less its gutters (width is what that window has). A dialog whose body grows stays
where it opened (`grows`); on a phone it is full height from the start, a short form's (`grows="form"`) as high as the
form. The frame itself never scrolls (`overflow-clip`), but in a window lower than 300 px, as of a phone on its side with
its keyboard up. Its head, body and foot scroll as one there (`low:`), so every field and button can be reached. So do a
sheet's.

An info dialog closes by its × at desktop widths and by a full-width *Close* at its foot at phone width, beside an
action of its own at the start. A confirmation is the `AlertDialog`, in the same frame's room: two buttons, the focus
on Cancel, no ×.

Every open dialog, sheet and drawer:

- keeps toasts clear of it (`toast-clear.ts`), as every open menu and popover does. Where no place is clear, a shown
  toast steps out of sight until it closes, never over its head or its close.
- puts the overlays opened inside it (a row's action sheet in a sheet) in its own element. Their presses and focus are
  its own, never under its page-wide block, and a tap on an item never reaches what lies under it.
- shows until it is gone what it last showed open, whatever its page still knows, and takes no press while it closes
  (`closing.ts`). Opened again meanwhile, it is a new window; a drawer turns round where it is, with the new words.
- stands its cards on its own fill. There `--card` is the popover's and `--selected-card` is `--selected-popover`; the
  cards are set apart by their line, as in the light.

`BottomSheet` takes a `side`: the foot, or the left or the right as a panel. A panel is as tall as the window, 25rem wide
and at most 55 % of it, and closes by its cross, a press beside it, Escape or a drag to its edge. It draws one ground
from edge to edge, under the camera and the home indicator too. A sheet that asks for `bleed` keeps its own content clear
of them: `px-sheet` pads a row by `--sheet-left` and `--sheet-right`, and `--sheet-foot` is what its last row leaves
free. When the window turns, an open sheet stands at its new side at once.

### Menus, the palette and tooltips

The menu spec (`components/menu-row.ts`), for the dropdown and the menu bar alike:

- rows a target tall;
- a chosen row's tick at its end (its room kept on every row that can be chosen, so shortcuts line up);
- a shortcut muted and gone under a finger;
- a two-line row's title on one line with its note wrapping;
- a greyed row dimmed all but its reason;
- a line before every labelled block;
- the menu as wide as its widest row between 12rem and 20rem (or the room beside its trigger).

The kit's `Menu` is an action sheet:

- on a phone-shaped window (the window's whole width there);
- under a finger on a window under 1024 px (a tablet held upright: the sheet near the thumb).

Everywhere else (a mouse's window or a large touch screen) it is a dropdown anchored at its trigger, its rows a
finger's target under a finger. Above or below its trigger it scrolls where the window is too short. So a row's menu in
a tall list opens beside its row (`side="right"`) and slides whole into the window.

The sheet's title sits over a line, and a group is set apart by an 8 px band of the quiet tint. In a short window its
list scrolls under its edge fades. The arrows, Home and End move among its items as in the dropdown.

The palette's rows are a target tall, each with its icon's room. Their shortcuts are key chips, gone under a finger. A
greyed row's reason is its second line. A search lists its rows as one list, best match first.

A tooltip (`Tip`) shows under the pointer and for the keyboard's focus. It never shows for the focus an overlay gives
back as it closes, nor over an open overlay. It keeps 8 px from the window's edge.

### The list row

The list row (`components/list.tsx`'s `ActionList` and `ActionRow`):

- a lead where the list has one;
- its words (`RowWords`: a strong title with its tag on its first line, its facts on a muted line, one line under a
  mouse and two under a finger, each fact kept whole with its dot);
- its action (under its words where the list is narrow);
- its icon button (`RowIconButton`).

The rows share their columns, a column no row fills taking no room.

An empty list is `Empty variant="row"` where its rows would stand. A whole sheet's or page's is the centred `Empty`,
with no box round it.

The row is one quiet box, a faint fill and a divider's hairline (no dashes), which a drop zone at rest shares.

### A dialog's fields and the table

A dialog's fields are `FormField` (its label over its control, its help and error under it), `FilePick`, `PathLine`
and `ChoiceRow`. The table is in `components/table.tsx`.

## Why this approach

From current practice for one React, Tailwind v4 and Radix codebase that serves both kinds of device:

- Semantic size tokens swapped by CSS, one class list per component. Tailwind v4's utilities read the variables
  (`h-control` is `height: var(--spacing-control)`). So swapping a variable resizes every control with nothing to edit
  in a component, and no component carries a platform variant.
- Variants for meaning only ([class-variance-authority](https://cva.style)): intent and hierarchy (`default`,
  `outline`, `ghost`; `sm`, `default`, `lg`), each size a token.
- Container queries for what sits in panels of any width. The viewport and the pointer are the tokens' and the
  adapter's alone.
- Responsive presentation, as [React Spectrum](https://react-spectrum.adobe.com)'s picker becomes a tray on a phone. It
  is one component, its presentation chosen by the adapter when it opens. Features never write two trees.
- Headless shared logic: the layout adapter, and the registries (the kit's `@ngfxe/ui-kit/registry`). The registries
  hold the sections, and the commands with their placements, as data, as
  [VS Code's contribution points](https://code.visualstudio.com/api/references/contribution-points) declare them.
  Every shell reads them.
- One command service (the kit's `createCommandService`; the app's `app/commands.ts`): the page's scopes and the
  running phone's in one. A key, a row or a menu item runs a command by its id, from the state of the moment it runs.
  The palette is the kit's (`patterns/command-palette`). The skin editor keeps its own key resolver
  (`features/skin-editor/useCanvasKeys.ts`), and its keys are not in the palette, which only opens it (*Skin editor*).

## The frame

The page's frame (the kit's `src/frame.ts`) is the box the page lays itself out in: the window. For a phone that is held
turned to the right (a face's `hold`), on a phone's screen that stands upright, it is the window with its sides swapped,
lying a quarter turn to the left in it. A person who turns the screen as they would turn the phone then sees the page
upright. Where the system turns the page itself, the window is already wide and the frame is the window.

One function decides the turn (`pageTurn`), and `keepFrame` keeps it: `body` has the transform, so an overlay comes along,
and `html` stays the window. An unturned page has no transform. Nothing else knows of the turn. A component asks the
frame, not the browser:

- in CSS `--app-w` and `--app-h` for the page's size, `--view-w` and `--view-h` for what an overlay may fill, and
  `--safe-top`, `--safe-right`, `--safe-bottom` and `--safe-left` for the safe areas;
- in code `useFrame()` for the size, `boxOf` for an element's box, `pointOf` for where a pointer is, `elementAt` for what
  lies at a point. In an unturned page they are the browser's own numbers.

On a page the system laid on its side a phone's browser keeps the notch's room free at both sides. The frame says at which
of the two the glass's foot is (`footSaid`, `data-foot` on `html`), and there the safe area is only what the glass's round
corners need. Where the browser doesn't say how it was turned, both sides stay as the browser has them. The stage ends
above the home indicator, and what lies round it has its colour.

Chrome on an iPhone lays such a page beside the notch itself and still gives it the notch as a safe area. The frame
measures which of the two a page has (`clearOf`): `100vw` is the browser's whole view there and the root's own width the
page's, and they differ by just the safe areas. Such a page (`data-clear`) keeps no room of its own at its sides, and the
strip the browser leaves beside it has the stage's colour. It can still slide back under the notch, as it does where it
was opened on its side. What is in sight is wider than the page then, by as much as it has slid: that much is its safe
area, and the frame brings the page back.

Three things follow the page's sides by themselves, so a component writes them as for an upright page:

- the variants `landscape:`, `portrait:`, `sm:`, `md:`, `max-sm:` and `max-md:` go by the page, and so does the layout's
  `orientation`. In an unturned page they are Tailwind's own;
- a box that scrolls one way alone is `scroll-down` or `scroll-across`, not an `overflow-x-hidden` beside an
  `overflow-y-auto`: in a turned page Chrome gives a finger no scroll where the other axis is hidden;
- a surface that keeps one direction for itself names it by the page (`--pan-down`, `--pan-across`), not by the window's
  `pan-y` and `pan-x`.

Two fingers on a phone's page zoom no more than the phone on its stage. Over a menu they are the browser's zoom of the
page. A page zoomed so says it (`pageZoomed`, `data-zoomed` on `html`), and until it is as before two fingers anywhere
bring it back.

## The shells

The running phone's page is drawn in one of three shells around one stage. All three are built from the same
registrations.

`shellLayout()` (`shared/layout/shell.ts`) picks the shell, and `ShellProvider` keeps it for the page:

- in the desktop app's window, always the desktop's;
- in a browser, the phone's on a phone-shaped window, a tablet's on a larger window under a finger alone, else the
  desktop's.

| | Desktop | Tablet | Phone |
|---|---|---|---|
| over the stage | the top bar: the wordmark, the way back (← All phones, asking as Stop asks), the phone's menus (the `menubar` placement), its name and state, the links (Guide, Privacy, Credits, the website, the source, *Try other projects*), the palette, Settings | the top bar, its menus as action sheets | nothing |
| beside the stage | the rail and the panel (the section shown, under the kit's `PanelHeader`, on the kit's well); under 1024 px the rail, the panel a modal drawer beside it | the rail, each icon over its word, and the panel | — |
| under the stage | one bar: the hint, the meters, and at its end the View menu and the size control (the phone's state is the top bar's alone) | as the desktop's, with a finger's targets | one bar: the meters, then the phone's controls, the app's button and the bar's toggle |
| the menu | the panel | the panel | a sheet a finger drags (the kit's `BottomSheet`): its head the way back (← All phones, asking as Stop asks), the phone's name and state and ⋯ (the links among its items), the sections as tabs |

On a phone that opens (a face whose positions lead to one another) the controls under the stage begin with one button,
*Lid* (`features/phone/shell/PoseSwitch.tsx`): quiet as the others, one word open and closed, so nothing beside it
moves; its sign, name and tooltip say what a press does (*Open lid*, *Close lid*). Until the person has opened or closed
a phone once in this browser it is in the accent colour and says it in full where there is room (`told` in
`registry/stage.tsx`); on a phone's window the room of those words stays the lid's, so the first press moves nothing
beside it either (`shared/layout/line.ts`). Nothing in a bar is ever filled. The same is in the Phone menu and the
palette. The View menus list the positions only where one button does not go through all of them. Pressed while the
phone starts, the lid moves as soon as the phone runs. Until then *Lid* and the handle on the case look pressed, and a
second press takes it back (`PhoneSession.poseWaits`).

The bar on a phone's window is the same for every phone: the network's bars and the speed at its start, then *Lid*
where the phone opens, *View* and the app's button before its end, each control its sign and its word (`barItems`, read
from the two registries), and there the place of the bars' arrow. The lights, the vibra and the sound are in the menu's
*Status* alone. On a page that lies on its side it is a rail along that side, in the same order, each sign over its
word.

Every bar under or beside the stage is spaced by one rule: there is one gap between any two neighbours, the arrow
included, from what one draws to what the next does. An item is as long as what it draws, a sign as what it fills of its
square (`features/chrome/BarSigns.module.css`), and no gap is wider for words that are not there. A line between two
groups stands in the middle of a gap. What is free is in one place: on a larger window at the bar's start, where the hint
stands, on a phone's between the status and the controls. The speed stands there, the last of its group, since its figure
changes its length: so nothing moves with it. `METERS` (`registry/meters.tsx`) is written in that order, from the end
that stands still. A phone's bar begins as far from the glass's end as the arrow's sign is from the other. On a larger
window the network has its name beside its sign too, as long as the hint does not need the room (`BAR_FIT` in
`shared/layout/shell.ts`). A development build's diagnostics mark is an item like the others, its sign alone where there
is no room for its words. In a phone's bar each item answers a finger on 44 px of the bar's length. A sign alone is
shorter than that, so it takes a press on the empty parts of its neighbours too; nothing that is drawn moves for it.
`test/bar-even.mjs` measures all of it.

What the phone's bar holds comes from one table of lengths (`shared/layout/line.ts`), and so does its gap: 28 px upright
and 30 px on its side where there is the room, never less than 10 px and 8 px. Upright from 320 px and on its side from
248 px of height all that is always there stands. Where the edge is shorter the gauge beside the speed's figure goes
first, then the speed and the network's bars, which the menu's *Status* says too. An item goes whole; none is cut. Every
control always stays.

What comes and goes stands beside the speed and moves that alone: the camera and the microphone in use, those the phone
wants and has not got, a gateway that fails, *Not saved*. On a phone's bar the first of them are signs in one item
(`meters/PlaceSigns.tsx`). Where the free room there is too little, *Not saved* gives up its words, then the network's
bars go and leave their place. On a computer's bar what comes takes its room from the hint, and is the first to give up
its words.

The speed in the bar is the mean of the last four seconds (`Pace` in `model/status/pulse.ts`). At real time it is 100 %
at most, since a phone that lost a moment makes up for it in the next. The last second's own figure is in *Status*.

One arrow hides the bars and brings them back, on every page and for every phone (`shell/BarCorner.tsx`): *Hide bar* and
*Show bar*. It stands in the page's corner, at the end of the phone's bar or of the status bar, and stays there when the
bar goes. Its sign is a chevron without a ground of its own that points the way the bar goes, and as the bar slides it
folds over, to point the way the bar comes. While the bar is hidden the chevron has a rim in the stage's colour, by
which it stands out from a phone's case that reaches under it. Hidden, it leaves the phone all but a slim strip of the
edge, along a side one that ends where the phone's drawn keys begin; under a finger a half round stands on that edge.
Where nothing of the phone lies past the strip a finger has 44 px there, and the chevron stands in the middle of these:
as far from the edge as in the bar, or in line with the column of drawn keys at that side. It stays there when these go
into a row below the display, where the display leaves it the room (`noteTabAxis`). At a page's left side, where the
five-way key stands in that corner, it lies along the page's foot in place of the side wherever the display is larger so
(`noteTabLies`): under the key, in what the glass keeps free there for its own line. Nothing else brings a bar back: no
time that passes, no tap on the stage. A bar that shows has its own row, so it never covers a key or a display.

The arrow covers no key, no sign beside the case and no display either, and hiding the bar never makes a phone smaller
(a drawn one, whose parts are laid on whole pixels, to 3 in 1000).
A phone held on its side whose case runs over the stage's edges stands in the stage's middle, or beside the strip
of the arrow where it is larger there (`largerBeside` in `stage/fitRoom.ts`).

One rule says when the bar shows (`barsOf` in `shared/layout/shell.ts`):

- on a phone's window as the person last left it, one choice for all phones, kept in the browser;
- beside a phone held on its side, hidden each time the page turns with it (`useLying`), so that the phone has the whole
  screen. The arrow's word holds until the next turn, and the kept choice is neither read nor changed;
- in *Full screen*, hidden as it comes on. On a computer and a tablet it hides the page's own bars and the menu's rail,
  which come back together, and the browser's full screen goes with it. On a phone's window it is the browser's alone, and isn't offered where a browser has none or
  the page is installed.

While the bars are hidden in either of the last two, a notice that is no error waits and is counted on the arrow. So does
one that was on the page as they were hidden: its toast goes at once, before the phone lies the other way. The browser's
own full screen, where there is one, is also asked for by the first touch after such a turn, as a browser gives it to a
press alone.

A bar that comes beside a phone in *Screen and keys* changes the size of its display and its keys, never their
arrangement: which keys lie at which side, in how many columns and rows, is chosen for the stage with the bar hidden
(`open` in `src/model/skin/closeUp.ts`). So no key is somewhere else for as long as the bar shows, also before the bar
was ever hidden: the arrow is measured for each place it has, and on a page that stands its size is known before it is
drawn (`footTab` in `shared/layout/occluders.ts`). Those at both sides of a display stay at their height as well, and
what the arrow took of a side is then the key's next to it: where a key was, a finger has it. They have one order on
every stage, each at its side as on the phone's case. On a low one the five-way key gives the others their height, and
then the display its margin.

Turning the device makes no display smaller by more than 3 in 100, in any browser and either way (the scene `turns`);
one window is named there with 4.3, that of Chrome on an iPhone 430 px wide. Beside a display that has keys at both its
sides there is half a gap between them for that. The column at its right is a finger's 44 px wide at the least, and no key
touches the page's edge. The five-way key is wider than any other key.

A camera or a microphone of this device that the phone has in use stays in sight with the bar hidden: a red mark with
its sign stands in the arrow's place, and the arrow's name says it (*Show bar, camera in use*). A press brings the bar
with its lamp, as before.

*View* and the app's sheet are one list for every phone as well (`registry/menus.test.ts`). View has the ways a phone is
shown, of a phone with more than one (*Screen and keys*, *Whole phone*, on a phone's window *Upright*), then *Full
screen*, *Screen size* and *Look*, then the rows only some phones have (their views, *Precise pen*, *Words on command
keys*, *Turn with my phone*, *Turn the menus*, whose words say what its next press turns), then *Appearance*. The View
menus of the top bar and at the bar's end have the same order. What a state forbids now (a closed lid, *Screen and keys*, a window that lies
on its side) stays in its place, grey, with its reason where its control was. What a phone can never use is left out, so
such a row stands after those every phone has. The app's sheet has five tabs, *Actions*, *Content*, *Config*, *Snaps*
and *Status*, and the rest under its ⋯; of a phone whose files can't be read *Content* says so. In a window that lies on
its side both come as a panel at the bar's side (`shell/sheetSide.ts`), over the bar, with a cross in place of the
handle: the phone stays in sight beside it, and every section keeps the layout it has upright. Both stay open while the
page is turned.

The lint keeps it so (the kit's `lint/homes.mjs`, the app's `scripts/lint-css.mjs`): the emulator's buttons for a phone
are drawn in the bar's files alone, only the bar's sheet gives them a size, and the bar and the menus name no phone. How
the device is held is read in the kit's `gravity.ts` alone. The names of a phone's keys stand in the app's list of
them (`model/skin/keys.ts`) and in that of the PC keys that press them.

The panel is `--chrome-panel` wide with its rail. It is `--chrome-panel-wide` under the comfortable density in a window
1280 px wide or more, and under either from 1440 px (`widePanel`). The comfortable rail has room for a word under each
icon.

Each shell is the kit's `AppFrame` filled (`features/phone/shell/DesktopShell.tsx`, `TabletShell.tsx`,
`PhoneShell.tsx`) around the one stage.

Closed with the pointer, the menu gives the keyboard back to the phone, whose keys come next. Closed with the keyboard,
the panel leaves it on the button that closed it; a drawer or a sheet gives it back to the button that a key opened it at
(`features/phone/menu/useMenuClosed.ts`). The menus of the top bar and of the bar under the
stage keep the same rule (`features/phone/menu/useBarMenu.ts`), and a window opened from one of their rows gives the
keyboard back as its menu would have. The phone's own windows (a call, a message) always leave it on the phone.
Any other window over the phone, Stop's question and the palette among them, gives it to the phone where a pointer
opened it, whatever closes it, and back to its button where a key did (`usePointerBack`). A row the arrow keys walk, the
browser of the phone's files and a control in a window still open have it back either way.

A section of the panel that is asked for with a key takes the keyboard, so that Tab goes on inside it. One that a click
shows beside the phone leaves it with the phone (`features/phone/menu/menuFocus.ts`).

A click on any other button, switch or link of the phone's page hands the keyboard to the phone, whose next key would be
lost at the control (`model/input/pointerFocus.ts`). It does so within the click, after the control's own work, so that
no key comes between. A slider, a text field, the browser of the phone's files and a row the arrow keys walk keep it,
and so does every control worked by the keyboard. Where the control opens a window or moves the keyboard itself, it
stays there. A window whose script loads the first time it opens (`features/chrome/lateWindow.tsx`) leaves the keyboard
at the control until it is there, so that no key goes astray meanwhile. A click on an empty place of the panel, one
between two choices or two menus' titles, or one on a control that is off hands it to the phone too, but where it
selected words, which the next key may copy.

A menu that stands over the page goes once something is sent to the phone from it: a file, a message, a call, the
operator's settings (`showPhone`). What the phone shows of it, or asks, is in view.

*Fit* keeps every key and screen clear of what each shell floats on the stage, measured as it is drawn
(`shared/layout/occluders.ts`). The install queue stands beside the phone instead, never over it. The phone is laid out in
the room it leaves (`StageArea.tsx`'s docks).

The install queue has one layout in every window (`panels/InstallPanel.tsx`). The file at work, or the one that waits
for its person, stands over the list and doesn't scroll away. Only a turned phone's window has no room for that, and
scrolls all of it. The others are in groups by where they stand, and their order never changes
(`model/content/queue.ts`). Where files that stand under one another have the same words on what is left to do on the
phone, the newest shows them, and the others have them for a screen reader. The list goes to a file just added to
others, and to one that came from the phone unless its person is using the list (`panels/queueSight.ts`). On an upright
phone's window the card is as tall in every state, so the phone above it keeps its size.

The phone never moves under a finger or a pressed mouse button. What would move it waits until its keys have been let
alone for a second, and isn't seen before (`useWhenQuiet`, `stage/docks.ts`).

A press counts for the button that it went down on, also where the button moves from under the finger: because the
device's keyboard comes or goes meanwhile, or did in the second before, or because the browser scrolls back to the field
a word was being typed in, once the finger has lifted (the kit's `moved-press.ts`). A finger or a mouse that slides off
its button still gives the press up, and the phone's keys and a list that scrolls are as they were.

What the page says of the phone has one place, the same for every phone: a strip at the stage's foot, over the bar on a
phone's window and over the status bar on a larger one (`stage/NoteStrip.tsx`). It never lies over the bar. One message
is seen at a time: the phone's state (off, its battery empty, its card being changed, its files not coming), then what it
asks for, then a restart its changes wait for, then its sound held back. Nothing is said of how a phone is held: the
page turns by itself, and *View* has the rest.

- *The phone is off*, with *Switch it on*, is said on every phone, whatever switched it off (`stage/OffNote.tsx`). The
  button goes with its press, so a second press can't switch the phone off again. It is back where the phone has stayed
  off for five seconds of its time.
- *Tap anywhere for sound* (*Click for sound* with a mouse) goes with that tap or after four seconds
  (`stage/SoundNote.tsx`). *Status* says it for as long as the sound is held.
- What the phone wants of this device's camera or microphone (*Microphone access is blocked*, `stage/MediaNote.tsx`)
  comes from its own keys. It is said for eight seconds, one kind at a time, what the browser asks about first. Then it
  folds into its sign in the bar (`meters/PlaceSigns.tsx`; on a computer `meters/CameraWanted.tsx` and
  `meters/MicWanted.tsx`). The sign is a warning for as long as the phone wants it and has none. Pressed, it says it
  again; while it is said, the sign opens the menu as always. While a call rings, nothing of this is said or shown.
- *The phone asks to be turned* stands for as long as its compass calibrates (`stage/CompassNote.tsx`).
- *Restart to apply 2 changes* stands for as long as they wait (`stage/RestartNote.tsx`). While the Configuration is in
  sight, its own card says it there.

On a phone's window the phone gives the strip room for as long as something stands in it. On a larger one it does so only
where the strip would lie on a key, a display, or the case of a phone sized to its room (`lineOnPhone`,
`stage/docks.ts`). For what the phone wants, room is made on both only where the strip would lie on a key or a display,
and for a message that goes by itself in a moment nothing moves (`NoteRoom`, `stage/NoteStrip.tsx`).

A press of a display that takes no touch does nothing, as on the phone itself, and nothing is said of it.

Only the place that is pressed lights up. A key of the phone may be there twice, on its case and at the page's button
beside it. A pointer lights the one it presses, a key of the computer's both (`isShownDown`).

A word that a display shows for the key beside it is that key only where the layout has none of these keys, as with the
9500's display large (`wordKeys`, `src/model/skin/closeUp.ts`). There each of its places presses its key whatever the
phone shows. Nothing of the page is drawn on a display at rest: such a place has a grey shade under the mouse and a
deeper one while it is pressed.

No key stays down under a question of the browser's. Every held key is let go of just before `getUserMedia` where the
browser may ask, because the finger's lift may go to its question and never reach the page. Where the browser has kept
an answer, a held key stays held (`store/live.ts`'s `question`).

A shell's parts ask the shell (`useShellLayout()`), never the window's media. Every change of the phone's room or size a
person makes eases from where the phone stood (`StageTransition`): the phone as one, or in *Screen and keys* the display
and each key from its own place, and at a new size the display alone. Keys put beside the display or below it are there
at once: the display alone eases, over them, so none is seen to cross it. What doesn't grow with the display is marked
`data-own-place` and moves along with the phone from where it was, at its own size: the signs beside the case, the lid's
button, a drawn phone's case and keys. What the window alone changes is laid out at once.
An iPhone's Chrome gives a turned page its size in a dozen small steps: under a finger these are waited out, and what
they came to is eased once, also where the turn shows the phone in another way (`useStageRoom` in
`shared/layout/room.ts`). A change of shell waits while a menu, a drawer or a popover is open or a field has the
keyboard. A modal dialog does not hold it.

### Home, a model's page and the Skins page

Home is the page the app opens at: every phone, under *Start new* and *Phone instances*. The app calls it *All phones*
wherever it names it or leads there (`model/home/words.ts`). The way back to it (`HomeWay`) is an arrow with those
words, or an icon of many where a bar has no room for them, never a bare arrow.

Home, a model's page and the Skins page share one top bar (`HomeBar`). It spans the window, as the phone's and the
editor's bars do. The page's column stands centred under it, at most `--spacing-page-max` wide.

Where the bar has room its tools carry their words, so a finger reads each name. Where it has none they give way one at
a time (`useGiveWay`):

- *Skin editor*'s word first;
- then *Try other projects*, the source and the website (into the Settings menu);
- *Overrides*, then the environment's name, and the page's title where it still has no room;
- *Credits*, then *Guide* last (into the menu too).

*Skin editor* never gives way (the Skins page's door: the Settings menu has no *Skin editor…*), nor does *Privacy*. A
phone-shaped window has no keyboard tools.

What gives way depends on the window's width and the bar's content alone: at each change the bar starts whole and takes
parts away until it fits, before the frame is drawn. A bar the window brought to a width holds the same as one opened
there. What runs past its end meanwhile is cut at the bar, so it never gives the page scrollbars.

These pages' status bar stands only while it has something to say (the core's news, *Loading…*, an error, a
development build's diagnostics mark), at every window and in both densities. While the browser's storage doesn't
answer, what helps stands there in place of the rest, on two lines where one is too short. On a phone's window the news
and the errors stand whole too, since a finger has no tooltip for the rest. It stands over the page's foot then, in
room the page keeps under its last row whether or not the bar is there (`barHeights.ts`'s `STATUS_ROOM`): nothing moves
as it comes and goes, scrolled or not, and it hides nothing one can press. While it is away its words are still a live
region, so what comes is read out.

On a phone turned on its side the page leads with its content: a tighter column and a compact head.

A view that fails as it is drawn leaves a card in its place, never an empty page (`app/PageBoundary.tsx`,
`PageFailure.tsx`). The card leads to all phones or loads the page again. A running phone goes on behind it: the card
shows the phone again, or stops it as Stop does.

## The rules

The rules are held by `@ngfxe/ui-kit/lint/kit-rules` (a UI's `npm run static`) and the end-to-end audits:

1. No restyling of the kit. An element of a kit component takes layout classes only (margin, flex and grid
   placement, width in the layout, order, span), never a size, colour, border, radius, font, padding or `style`. A
   page's CSS declares nothing on a kit class or a `data-slot`.
2. No platform branch in a feature. `useLayout`, `usePresentation`, `matchMedia`, `innerWidth`, `visualViewport`
   and the pointer and viewport variants (`pointer-coarse:`, `sm:` … `2xl:`) belong to the kit's presentation
   components and the shells alone.
3. Values are tokens, spaces the scale: no colour, z-index, duration or easing of a page's own; no arbitrary
   padding, margin, gap or inset; no control's height or icon's size from Tailwind's scale. Each is held to a
   baseline that only shrinks.
4. The type is its roles ([the type](#the-type)): no size, line height, tracking, weight or face but a role's, no
   italic, no `font-semibold` without `font-heading`, in the app's sources and the kit's own.
5. The computed audit, on the gallery and every page in both densities: every text's size and line height a token
   pair, every control a token's height, icons and radii tokens, no button's label on two lines.
6. No desktop idioms on touch: no target under 44 × 44 px, no name that only a tooltip gives, no shortcut hint, no
   hover-only affordance, no dropdown where a sheet belongs, no menu bar.
7. Toasts cover no primary action, and never the running phone's keys or screens.

   - The running phone's view gives the kit its room (`useToastRoom`), and the kit's `toastLane` places each toast
     where it covers nothing, short of the hidden bars' arrow. A phone that fills a page on its side leaves no such
     place: an error's toast stands over the foot of its display there, over no key. Where the display is too small for
     that, it stands in the stage's corner, as wide as hides the least of the display. A notice that is no error is
     held while the phone has the whole screen.
   - A menu or a popover that opens over a toast has it step aside, once, as it opens. The toast then stays where it
     stepped, so nothing moves under the pointer as the menu closes.
   - On a phone's window, words no clear lane holds stand across the whole bar, rising from its foot. They stand over
     the bar's controls while they show, and never over the keys. A press there outside the toast's own buttons is
     the bar's, so View and App still answer. A toast just above the bar comes and goes where it stands, never
     sliding over the bar. A phone turned on its side keeps a larger window's toast.
   - Every toast has its close at its top end, in every window and under every pointer. It is the kit's ghost × named
     *Close*, in a room kept for it beside the words. It closes the toast at once, as a swipe does (a swipe a pointer
     cannot tell). The toast's own action stays beside the words.
   - A screenshot that an app saved is said with its place, by a toast where the window has no hint line.
   - That the page started a phone again by itself is no toast. The bar says it for a moment, a phone's bar over its
     meters. Where the bar stands along the side it is said beside the phone, or not at all where there is no room.
     The phone neither moves nor changes its size for it (`stage/BackNote.tsx`).
   - A page says its notices through `notify`.

   Held on every registered skin (`toastLane.test.ts`) and in the browser (the `toasts` scene).

What each UI breaks today stands in its baseline, and the list only shrinks.

## How to add

| To add | Edit only | It appears |
|---|---|---|
| a component | the kit (`src/components/`), its gallery entry, its row in the kit's README | wherever it is used, in both densities |
| a difference of presentation between devices | a presentation component in the kit | wherever that component is used |
| a token | `@ngfxe/ui-tokens`'s schema (group, axis, role, utility), then its value in every theme package; `npm run gen` | every component that reads it (the completeness check names a theme that lacks it) |
| a command of the running phone | one registration in `features/phone/registry/commands.ts`: its items and its placements (`PLACEMENTS`: `menubar`, `palette`, `view`, `appearance`, `stage`, `more`) | the menus, the palette, the View menu and sheet, the phone sheet's ⋯, as it names them (`commands.test.ts`); a row of View in the one order (`menus.test.ts`) |
| an appearance's choice (the theme, the accent, the stage) | `features/theme/appearance.ts` (`appearanceIn`) | the Settings menu on the desktop and the tablet, the phone's View sheet's Appearance group, the palette (`shells.test.tsx`) |
| a command of the page | one registration in `app/paletteCommands.tsx` (a key of its own: `PAGE_SCOPE`, `PAGE_KEYS`) | the palette, under its heading (`paletteCommands.test.ts`) |
| a section of the running phone's menu | one row of `features/phone/registry/sections.ts` (its id in the store's `MENU_SECTIONS`) | the desktop's rail and panel, the phone sheet's tabs, the palette |
| a meter of the running phone's status | one row of `features/phone/registry/meters.tsx` (its places: `bar`, `line`) | the desktop's status bar, the phone's status line (`shells.test.tsx`) |
| a value of the phone's status that moves with every report, as its speed and time do | its name in `model/status/pulse.ts` (`Pulse`) | where a component asks the store for it alone (`useApp((s) => s.pulse.pace.pct)`); the phone's view isn't drawn again for it (`PhoneScreen.test.tsx`) |
| a control of the stage | one row of `features/phone/registry/stage.tsx` (its places: `end`, `bar`) | the bar's end, the phone's bar, kept clear by *Fit* (`model/skin/scene.ts`); in the list's order for every phone (`registry/bar.ts`, `bar.test.ts`) |
| a difference between the shells | the shells' parts (`features/phone/shell/`), through `useShellLayout()` | that shell alone |
