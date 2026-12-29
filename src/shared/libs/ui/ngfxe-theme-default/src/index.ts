// SPDX-License-Identifier: MPL-2.0
// The default theme, Monolith: graphite neutrals with no hue, one signal blue, hairlines in place of shadows (a soft
// one under what floats, a chosen thumb and a switch's knob), Geist for every word and Geist Mono for code and section
// labels; dark first. Values and fonts only (`@ngfxe/ui-tokens`' contract names them); `npm run gen` writes them out as
// CSS (`generated/theme.css`, and `generated/theme.scoped.css` under `[data-ui-theme="default"]`).
//
// Colours, in OKLCH: light has three surfaces, two interaction fills, a quiet tint that shows the same step on every
// surface (a secondary button, a track), one hairline and a floating surface's edge, and a field's edge at the faint
// level (3:1 on every surface); in dark the surfaces step up evenly with elevation, and the secondary and faint words
// step down with them. The outline system these serve is `docs/architecture/ui.md#outlines`.

import { defineTheme } from "@ngfxe/ui-tokens/theme";

/** The faces: their Latin and Latin Extended files (the rest of a page's text falls back to the system's). */
const LATIN =
  "U+0000-00FF, U+0131, U+0152-0153, U+02BB-02BC, U+02C6, U+02DA, U+02DC, U+0304, U+0308, U+0329, U+2000-206F, U+20AC, U+2122, U+2191, U+2193, U+2212, U+2215, U+FEFF, U+FFFD";
const LATIN_EXT =
  "U+0100-02BA, U+02BD-02C5, U+02C7-02CC, U+02CE-02D7, U+02DD-02FF, U+0304, U+0308, U+0329, U+1D00-1DBF, U+1E00-1E9F, U+1EF2-1EFF, U+2020, U+20A0-20AB, U+20AD-20C0, U+2113, U+2C60-2C7F, U+A720-A7FF";

const SANS =
  '"Geist Variable", ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif';
const MONO =
  '"Geist Mono Variable", ui-monospace, "Cascadia Mono", "SF Mono", Menlo, Consolas, "Liberation Mono", monospace';

/** No shadow under a card, and one under a control: a chosen thumb's, a switch's knob's and the immersive view's pill's
 *  (below); one soft shadow under what floats over the page (and its hairline): a menu's and a popover's, a dialog's
 *  and a sheet's deeper. Neutral, in both modes; the dark's deeper, as a dark page needs. */
const SHADOW_MENU = "0 1px 2px rgb(0 0 0 / 0.06), 0 6px 20px -4px rgb(0 0 0 / 0.14)";
const SHADOW_OVERLAY = "0 2px 4px rgb(0 0 0 / 0.06), 0 24px 56px -12px rgb(0 0 0 / 0.28)";
const DARK_MENU = "0 1px 2px rgb(0 0 0 / 0.3), 0 8px 24px -4px rgb(0 0 0 / 0.5)";
const DARK_OVERLAY = "0 2px 4px rgb(0 0 0 / 0.3), 0 28px 64px -12px rgb(0 0 0 / 0.7)";

/** A chosen thumb (a segment's, a tab's): a lighter surface raised by a soft shadow, no line of its own; in the dark
 *  a faint light on its top edge too. */
const THUMB = "0 1px 2px rgb(0 0 0 / 0.08), 0 1px 1px rgb(0 0 0 / 0.04)";
const DARK_THUMB = "0 1px 2px rgb(0 0 0 / 0.35), inset 0 1px 0 rgb(255 255 255 / 0.04)";

/** The neutral scale: one hue-less OKLCH ramp a mode, each step one job (`docs/architecture/ui.md#the-palette`). The
 *  surfaces rise with elevation (sunken, page, raised, floating); the lines step from the hairline to the 3:1 control
 *  edge; the words take the two ends. Every neutral token below is one of these, or the words' colour laid over its
 *  ground (the tint and the hover and pressed steps), never a grey of its own. */
const LIGHT = {
  sunken: "oklch(0.935 0 0)",
  page: "oklch(0.985 0 0)",
  raised: "oklch(1 0 0)",
  floating: "oklch(1 0 0)",
  hairline: "oklch(0.92 0 0)",
  edge: "oklch(0.88 0 0)",
  strong: "oklch(0.83 0 0)",
  control: "oklch(0.6 0 0)",
  secondary: "oklch(0.49 0 0)",
  words: "oklch(0.2 0 0)",
} as const;
const DARK = {
  sunken: "oklch(0.11 0 0)",
  page: "oklch(0.165 0 0)",
  raised: "oklch(0.2 0 0)",
  floating: "oklch(0.235 0 0)",
  hairline: "oklch(0.27 0 0)",
  edge: "oklch(0.31 0 0)",
  strong: "oklch(0.37 0 0)",
  control: "oklch(0.53 0 0)",
  secondary: "oklch(0.68 0 0)",
  words: "oklch(0.91 0 0)",
} as const;

/** Shared by both modes: the marks that read the hue, the live mark. */
const BOTH = {
  live: "oklch(0.55 0.21 27)",
  "live-foreground": "oklch(0.99 0 0)",
  // a state's mark: the status colours, the faint words' grey for a quiet one
  "status-live": "var(--success)",
  "status-warn": "var(--warning)",
  "status-quiet": "var(--faint-foreground)",
  "status-error": "var(--destructive)",
} as const;

/** The controls' comfortable values: a finger, a narrow window. */
const COMFORTABLE = {
  "text-micro": "0.75rem",
  "text-micro--line-height": "1rem",
  "text-note": "0.8125rem",
  "text-note--line-height": "1.125rem",
  "text-body": "1rem",
  "text-body--line-height": "1.375rem",
  "text-field": "1rem",
  "text-field--line-height": "1.375rem",
  "text-title": "1.25rem",
  "text-title--line-height": "1.75rem",
  "text-section-title": "1.125rem",
  "text-section-title--line-height": "1.5rem",
  "text-card-title": "1.25rem",
  "text-card-title--line-height": "1.75rem",
  "text-label": "0.75rem",
  "text-label--line-height": "1rem",
  "spacing-control-sm": "2.5rem",
  "spacing-control": "2.75rem",
  "spacing-control-lg": "3rem",
  "spacing-card": "3.5rem",
  "spacing-input": "2.75rem",
  "spacing-icon": "1.25rem",
  "spacing-icon-sm": "1.125rem",
  "spacing-icon-xs": "1rem",
  "spacing-row-y": "0.6875rem",
  "spacing-row-x": "1rem",
  "spacing-gap": "0.75rem",
  "spacing-gap-lg": "1rem",
  "spacing-pad": "1rem",
  "spacing-badge": "1.375rem",
  "spacing-switch-w": "2.75rem",
  "spacing-switch-h": "1.625rem",
  "spacing-thumb": "1.375rem",
  "spacing-check": "1.25rem",
  // a finger's 44 px
  "spacing-target": "2.75rem",
  // a tree's level, a group's in a list: 16 px
  "spacing-indent": "1rem",
  // a small control's 40 px grows 2 px each side to a finger's 44
  "spacing-hit": "0.125rem",
  // a settings row in two columns: a label column of 192 px, a choice 288 px wide; rows 20 px apart
  "spacing-form-label": "12rem",
  "spacing-form-gap": "1.25rem",
  "spacing-field": "18rem",
  // the rail 64 px: a word under each icon
  "chrome-rail": "4rem",
} as const;

export default defineTheme({
  id: "default",
  name: "Monolith",
  description: "Graphite neutrals, one signal blue, hairlines; Geist",
  // Minimal by default, and Phone lights on the 3220 (its grip's eight lights)
  stage: { default: "minimal", lights: ["RH-37"] },
  fonts: [
    {
      family: "Geist Variable",
      weight: "100 900",
      files: [
        {
          src: "@fontsource-variable/geist/files/geist-latin-wght-normal.woff2",
          format: "woff2-variations",
          unicodeRange: LATIN,
        },
        {
          src: "@fontsource-variable/geist/files/geist-latin-ext-wght-normal.woff2",
          format: "woff2-variations",
          unicodeRange: LATIN_EXT,
        },
      ],
      licence: "OFL-1.1",
      source: "Geist, by Vercel (@fontsource-variable/geist)",
    },
    {
      family: "Geist Mono Variable",
      weight: "100 900",
      files: [
        {
          src: "@fontsource-variable/geist-mono/files/geist-mono-latin-wght-normal.woff2",
          format: "woff2-variations",
          unicodeRange: LATIN,
        },
      ],
      licence: "OFL-1.1",
      source: "Geist Mono, by Vercel (@fontsource-variable/geist-mono)",
    },
  ],
  light: {
    ...BOTH,
    // a chosen value: a light tint of the hue (a card's the same, the schema's own; its line, 3:1, is each mode's)
    selected: "color-mix(in oklab, var(--primary) 7%, transparent)",
    background: LIGHT.page,
    foreground: LIGHT.words,
    card: LIGHT.raised,
    "card-foreground": LIGHT.words,
    popover: LIGHT.floating,
    "popover-foreground": LIGHT.words,
    // a secondary button's fill: the quiet tint, the same step on every surface
    secondary: "var(--tint)",
    "secondary-foreground": LIGHT.words,
    // an element's quiet fill (a skeleton, a key cap): the tint
    muted: "var(--tint)",
    // 4.5:1 on the page, a card, the well and the pressed step
    "muted-foreground": LIGHT.secondary,
    // 3:1 on the page, a card and the well
    "faint-foreground": LIGHT.control,
    // the hover and pressed steps: the words' colour laid over whatever a control rests on, 1.14:1 and 1.20:1 on
    // every ground (`STEPS`)
    hover: "color-mix(in oklab, var(--foreground) 6.5%, transparent)",
    "hover-foreground": LIGHT.words,
    pressed: "color-mix(in oklab, var(--foreground) 11.5%, transparent)",
    // the quiet tint (the words' colour, a little of it) and its steps over it
    tint: "color-mix(in oklab, var(--foreground) 5%, transparent)",
    "tint-hover": "color-mix(in oklab, var(--foreground) 12%, transparent)",
    "tint-pressed": "color-mix(in oklab, var(--foreground) 17%, transparent)",
    // the destructive tint held: a little more of the tone, to stand a click's step past its hover
    "destructive-tint-pressed": "color-mix(in oklab, var(--destructive) 27%, transparent)",
    thumb: "var(--card)",
    // the section a side menu shows: a grey, 1.28:1 on the page
    "nav-current": "color-mix(in oklab, var(--foreground) 12%, transparent)",
    knob: LIGHT.raised,
    choice: "transparent",
    // the lines: few and quiet, one hairline (a divider, a container's edge), a floating surface's edge, the strong
    // line a card's edge steps to under the pointer; a field's edge at the control level (3:1)
    border: LIGHT.hairline,
    edge: LIGHT.edge,
    "edge-hover": LIGHT.strong,
    input: "var(--faint-foreground)",
    "control-edge": "var(--border)",
    scrim: "rgb(0 0 0 / 0.32)",
    primary: "var(--hue-light)",
    "primary-foreground": "var(--hue-light-text)",
    // the primary's steps a little less of its white words than the dark's: held a click's step past the hover, its
    // words still 4.5:1 on it in every hue
    "primary-hover": "color-mix(in oklab, var(--primary), var(--primary-foreground) 5.5%)",
    "primary-pressed": "color-mix(in oklab, var(--primary), var(--primary-foreground) 9.5%)",
    ring: "var(--hue-light)",
    // a chosen value's line, 3:1 on every surface
    "selected-border": "color-mix(in oklab, var(--primary) 75%, transparent)",
    // the tones: one lightness (0.48) for every tone, each at nine tenths of the chroma its hue reaches there (red
    // 0.15, green 0.12, amber 0.10), so none shouts louder than another; 5.9:1 or more on the page as words
    destructive: "oklch(0.48 0.15 27)",
    "destructive-foreground": "oklch(0.99 0 0)",
    success: "oklch(0.48 0.12 150)",
    warning: "oklch(0.48 0.1 62)",
    "shadow-menu": SHADOW_MENU,
    "shadow-overlay": SHADOW_OVERLAY,
    "shadow-float": SHADOW_MENU,
    "shadow-sheet": SHADOW_OVERLAY,
    "shadow-thumb": THUMB,
    // the emulator: the running phone's menu (the headers' surface; the open body's well a step darker, greyer; its
    // controls a step lighter; the shadow at an edge of the well that hides more); on the well, the secondary words a
    // step darker (5.0:1), the faint level too (3.4:1, also on the stage) and the selection's line firmer
    "menu-bar": LIGHT.page,
    "menu-well": LIGHT.sunken,
    "menu-control": LIGHT.raised,
    "menu-muted": "var(--muted-foreground)",
    "menu-faint": "var(--faint-foreground)",
    "menu-selected-border": "color-mix(in oklab, var(--primary) 80%, transparent)",
    "menu-shade": "rgb(0 0 0 / 14%)",
    // the phone's stage: a real floor; on the Dynamic stage the screen's light round the phone, a tint on the soft
    // grey (a white screen's light does not show on it, a coloured one's does)
    stage: "oklch(0.95 0 0)",
    "stage-glow": "oklch(1 0 0)",
    "shadow-phone": "0 1px 2px rgb(15 20 30 / 6%), 0 12px 32px -8px rgb(15 20 30 / 22%)",
    // a picture look's shadow: its silhouette darkened, blurred, dropped, faded
    "shadow-photo-blur": "10px",
    "shadow-photo-y": "10px",
    "shadow-photo-opacity": "0.3",
    "stage-floor": "rgb(15 20 30 / 34%)",
    "stage-ambient": "0.3",
    "stage-ambient-lift": "-0.3",
    // the dither: the blend by which its tile's levels are added to this mode's stage colour
    "stage-dither-add": "color-dodge",
    // where typing goes: the glow round the phone's outline — the hue, which a light backdrop and its tints leave
    // readable —, and how much of it shows while the pointer, not the keyboard, gave the phone the focus
    "focus-glow": "color-mix(in oklab, var(--ring) 78%, transparent)",
    // a key's highlight on the phone: the hue toward white, which a black cap and a silver one both show
    "hl-colour": "color-mix(in oklab, var(--ring) 62%, white)",
    "focus-glow-level": "0.3",
    "focus-glow-level-keys": "0.46",
    // the skin editor's mirror as a line in the panels: its teal darkened to 3:1
    "mirror-border": "oklch(0.58 0.11 190)",
    // the status bar's lamps: the strip's four, as words and signs the bar can carry
    "lamp-light": "#8f5f00",
    "lamp-keys": "#0b62cf",
    "lamp-vibra": "#b54708",
    "lamp-sound": "#177a35",
    // the firmware studio: a privacy class above private, and the die map's regions
    privacy: "oklch(0.48 0.17 320)",
    "region-mcu": "oklch(0.58 0.13 255)",
    "region-hole": "oklch(0.58 0.2 340)",
    "region-ppm": "oklch(0.62 0.13 155)",
    "region-ucp": "oklch(0.62 0.1 200)",
    "region-pmm": "oklch(0.72 0.15 65)",
    "region-sectors": "oklch(0.66 0.17 35)",
    "region-erased": LIGHT.edge,
    "region-data": LIGHT.control,
    // the catalog browser: the photos' white ground, which a photo multiplies onto
    "catalog-picture": "oklch(1 0 0)",
  },
  dark: {
    ...BOTH,
    // a chosen value, on a row and on a card: more of the hue than light's, which a dark ground all but swallows (7%
    // read as no tint at all); 15%, the most a chosen card's muted words allow at 4.5:1 in every hue
    selected: "color-mix(in oklab, var(--primary) 15%, transparent)",
    "selected-card": "color-mix(in oklab, var(--primary) 15%, var(--card))",
    // in a dialog, a sheet or a popover, lighter than a card: 10%, since at 15% the same words fall to 4.1:1 (graphite)
    "selected-popover": "color-mix(in oklab, var(--primary) 10%, var(--popover))",
    background: DARK.page,
    foreground: DARK.words,
    card: DARK.raised,
    "card-foreground": DARK.words,
    popover: DARK.floating,
    "popover-foreground": DARK.words,
    secondary: "var(--tint)",
    "secondary-foreground": DARK.words,
    muted: "var(--tint)",
    "muted-foreground": DARK.secondary,
    "faint-foreground": DARK.control,
    // the hover and pressed steps, 1.13 to 1.17:1 and 1.17 to 1.22:1 on the page, a card and a dialog (`STEPS`); the
    // secondary words keep 4.5:1 on the pressed step over a dialog
    hover: "color-mix(in oklab, var(--foreground) 6.5%, transparent)",
    "hover-foreground": DARK.words,
    pressed: "color-mix(in oklab, var(--foreground) 9.75%, transparent)",
    // an item's step over a track's tint: a little less of the words, so it stays in the hover's band on a dialog and
    // clears its floor on the well
    "track-hover": "color-mix(in oklab, var(--foreground) 6.25%, transparent)",
    tint: "color-mix(in oklab, var(--foreground) 7%, transparent)",
    "tint-hover": "color-mix(in oklab, var(--foreground) 12.5%, transparent)",
    "tint-pressed": "color-mix(in oklab, var(--foreground) 16%, transparent)",
    // the chosen thumb a step above its track on any surface
    thumb: "color-mix(in oklab, var(--foreground) 12%, transparent)",
    // the section a side menu shows: more of the words than light's, which a dark rail all but hides; the grey a chosen
    // thumb has on its track
    "nav-current": "color-mix(in oklab, var(--foreground) 16%, transparent)",
    knob: "oklch(0.95 0 0)",
    choice: "transparent",
    border: DARK.hairline,
    edge: DARK.edge,
    "edge-hover": DARK.strong,
    input: "var(--faint-foreground)",
    "control-edge": "var(--border)",
    scrim: "rgb(0 0 0 / 0.6)",
    primary: "var(--hue-dark)",
    "primary-foreground": "var(--hue-dark-text)",
    ring: "var(--hue-dark)",
    "selected-border": "color-mix(in oklab, var(--primary) 70%, transparent)",
    // the tones: one lightness (0.74), each at nine tenths of its hue's reach there (red 0.14, green 0.15, amber
    // 0.14); 6.8:1 or more on a dialog as words
    destructive: "oklch(0.74 0.14 25)",
    "destructive-foreground": "oklch(0.17 0.03 25)",
    success: "oklch(0.74 0.15 155)",
    warning: "oklch(0.74 0.14 75)",
    "shadow-menu": DARK_MENU,
    "shadow-overlay": DARK_OVERLAY,
    // what floats carries the floating edge (`--edge`) and one of the two shadows: anchored, the menu's; modal, the
    // overlay's
    "shadow-float": DARK_MENU,
    "shadow-sheet": DARK_OVERLAY,
    "shadow-thumb": DARK_THUMB,
    "menu-bar": DARK.page,
    "menu-well": DARK.sunken,
    "menu-control": DARK.raised,
    // the steps on the well, darker than the page: a little more of the words, to the same 1.15:1
    "menu-hover": "color-mix(in oklab, var(--foreground) 9%, transparent)",
    "menu-pressed": "color-mix(in oklab, var(--foreground) 13.5%, transparent)",
    "menu-muted": "var(--muted-foreground)",
    "menu-faint": "var(--faint-foreground)",
    "menu-selected-border": "var(--selected-border)",
    "menu-shade": "rgb(0 0 0 / 50%)",
    stage: DARK.sunken,
    "stage-glow": "oklch(0.2 0 0)",
    "shadow-phone": "0 2px 4px rgb(0 0 0 / 30%), 0 24px 48px -12px rgb(0 0 0 / 60%)",
    "shadow-photo-blur": "16px",
    "shadow-photo-y": "14px",
    "shadow-photo-opacity": "0.8",
    "stage-floor": "rgb(0 0 0 / 70%)",
    "stage-ambient": "0.22",
    "stage-ambient-lift": "1",
    "stage-dither-add": "screen",
    // on the dark stage the glow is light — white with the hue in it — whatever the screen's light behind it
    "focus-glow": "color-mix(in oklab, color-mix(in oklab, var(--ring) 45%, white) 80%, transparent)",
    // a key's highlight, lighter on the dark stage
    "hl-colour": "color-mix(in oklab, var(--ring) 50%, white)",
    "focus-glow-level": "0.24",
    "focus-glow-level-keys": "0.38",
    "mirror-border": "var(--edit-mirror)",
    "lamp-light": "#ffdc5a",
    "lamp-keys": "#78c8ff",
    "lamp-vibra": "#ff8a55",
    "lamp-sound": "#6ee66e",
    privacy: "oklch(0.75 0.14 320)",
    "region-mcu": "oklch(0.65 0.13 255)",
    "region-hole": "oklch(0.68 0.19 340)",
    "region-ppm": "oklch(0.68 0.13 155)",
    "region-ucp": "oklch(0.68 0.1 200)",
    "region-pmm": "oklch(0.76 0.15 65)",
    "region-sectors": "oklch(0.7 0.16 35)",
    "region-erased": DARK.edge,
    "region-data": DARK.control,
    // a step below white: no glare on the dark page
    "catalog-picture": "oklch(0.86 0 0)",
  },
  comfortable: COMFORTABLE,
  compact: {
    "text-micro": "0.6875rem",
    "text-micro--line-height": "1rem",
    "text-note": "0.75rem",
    "text-note--line-height": "1rem",
    "text-body": "0.8125rem",
    "text-body--line-height": "1.25rem",
    "text-field": "0.8125rem",
    "text-field--line-height": "1.25rem",
    "text-title": "0.9375rem",
    "text-title--line-height": "1.375rem",
    "text-section-title": "0.875rem",
    "text-section-title--line-height": "1.25rem",
    "text-card-title": "1.0625rem",
    "text-card-title--line-height": "1.5rem",
    "text-label": "0.6875rem",
    "text-label--line-height": "1rem",
    "spacing-control-sm": "1.75rem",
    "spacing-control": "2rem",
    "spacing-control-lg": "2.25rem",
    "spacing-card": "2.75rem",
    "spacing-input": "2rem",
    "spacing-icon": "1rem",
    "spacing-icon-sm": "1rem",
    "spacing-icon-xs": "0.875rem",
    "spacing-row-y": "0.375rem",
    "spacing-row-x": "0.75rem",
    "spacing-gap": "0.5rem",
    "spacing-gap-lg": "0.75rem",
    "spacing-pad": "1rem",
    "spacing-badge": "1.125rem",
    "spacing-switch-w": "2rem",
    "spacing-switch-h": "1.125rem",
    "spacing-thumb": "0.875rem",
    "spacing-check": "1rem",
    // a pointer's 28 px (a menu's item, the stage's size control's parts)
    "spacing-target": "1.75rem",
    "spacing-indent": "0.75rem",
    // no hit area round a control under a fine pointer alone
    "spacing-hit": "0px",
    // a settings row in two columns: a label column of 160 px, a choice 288 px wide; rows 16 px apart
    "spacing-form-label": "10rem",
    "spacing-form-gap": "1rem",
    "spacing-field": "18rem",
    // the rail 48 px: its icons alone
    "chrome-rail": "3rem",
  },
  // a touch laptop: compact, its isolated controls and inline links keep a finger's 44 px hit area
  touch: {
    "spacing-hit": "0.375rem",
    "spacing-hit-text": "max(0px, (2.75rem - var(--text-note--line-height)) / 2)",
  },
  fixed: {
    // the type; a page's title
    // a finger's target whatever the density (a touch laptop's compact controls keep it as their hit area)
    "spacing-finger": "2.75rem",
    "text-page-title": "1.375rem",
    "text-page-title--line-height": "1.75rem",
    "tracking-label": "0.06em",
    "tracking-tight": "-0.015em",
    "font-weight-normal": "400",
    "font-weight-medium": "450",
    "font-weight-control": "400",
    "font-weight-strong": "500",
    "font-weight-semibold": "600",
    "font-sans": SANS,
    "font-mono": MONO,
    "font-heading": SANS,
    // a section's label and a menu's group in capitals; blue where the person chose no hue
    "font-label": "var(--font-mono)",
    "label-case": "uppercase",
    "icon-stroke": "1.5",
    "hue-default": "blue",
    // the pages' rhythm: the same in both densities (a phone's width changes only the pad and the pictures)
    "spacing-page-max": "75rem",
    "spacing-page-narrow": "68.75rem",
    "spacing-page-pad": "1.5rem",
    "spacing-page-gap": "2.5rem",
    "spacing-section-gap": "0.75rem",
    "spacing-grid-min": "20rem",
    "spacing-grid-gap": "0.75rem",
    "spacing-card-gap": "1rem",
    "spacing-picture-card": "9.25rem",
    "spacing-picture-head": "8.25rem",
    "spacing-picture-row": "2.75rem",
    "spacing-row-page": "4.5rem",
    "spacing-row-image": "4rem",
    "spacing-tab-page": "2.5rem",
    // a meter 28 px, inside the status bar (32 px, or its controls' height where it holds any: 40 when comfortable)
    "spacing-meter": "1.75rem",
    // the one field a bar holds (the Commands field): 32 px whatever the density, a finger's 44 from its hit band
    "spacing-bar-field": "2rem",
    // the chrome: the top bar 48 px, the desktop's status bar 32 (a bar holding controls as tall as they are: the
    // app's 40 when comfortable), the phone's bar 44, the panel 400 with its rail (448 under the comfortable density
    // from 1280 px), a control on the stage 16 px from its edges
    "chrome-top-bar": "3rem",
    "chrome-status-bar": "2rem",
    "chrome-phone-bar": "2.75rem",
    "chrome-panel": "25rem",
    "chrome-panel-wide": "28rem",
    "chrome-inset": "1rem",
    // the radii, 3 · 4 · 6 · 10 px: a badge and a key, a control, a card and a menu, a dialog and a sheet
    radius: "0.375rem",
    "radius-sm": "calc(var(--radius) - 3px)",
    "radius-md": "calc(var(--radius) - 2px)",
    "radius-lg": "var(--radius)",
    "radius-xl": "calc(var(--radius) + 4px)",
    // motion: a colour's change 100 ms, a press or a thumb 160, a panel 200 in and 150 out, the phone's size step 220,
    // a changed row's highlight fading 700; on a quick-out curve in, a quick-in one out, a spring for what a finger
    // drags
    "dur-fast": "100ms",
    dur: "160ms",
    "dur-panel": "200ms",
    "dur-panel-out": "150ms",
    "dur-size": "220ms",
    "dur-linger": "700ms",
    "dur-reveal": "2.6s",
    "ease-out": "cubic-bezier(0.2, 0, 0, 1)",
    "ease-in": "cubic-bezier(0.4, 0, 1, 1)",
    "ease-spring": "cubic-bezier(0.32, 0.72, 0, 1)",
    "default-transition-duration": "100ms",
    "default-transition-timing-function": "cubic-bezier(0.2, 0, 0, 1)",
    // the layers: the page; what stands on the stage; the bars over it and a floating notice; menus; dialogs and
    // sheets; a toast and the page's drop target over everything
    "z-base": "0",
    "z-raised": "20",
    "z-chrome": "40",
    "z-popover": "50",
    "z-overlay": "50",
    "z-toast": "60",
    // the states: disabled at .5 (its words 3:1 and more), the pointer kept (its reason still shows); one focus ring,
    // 2 px, one line: on a control's edge (over its 1 px line, a pixel past it), apart from a fill in its own hue,
    // inside a row or a menu item
    "opacity-disabled": "0.5",
    "focus-width": "2px",
    "focus-offset": "-1px",
    "focus-offset-apart": "2px",
    "focus-offset-inset": "-2px",
    // the toasts' lane (`@ngfxe/ui-kit/components/sonner`): a toast 356 px wide (256 in a narrow lane) and 96 tall at
    // most, one of a line 40 in a bar's band; the lane 16 px from what it keeps clear of, searched in steps of 8; under
    // the top bar on a finger's page, over the status bar on a pointer's
    "toast-width": "356px",
    "toast-width-narrow": "256px",
    "toast-height": "6rem",
    "toast-band": "2.5rem",
    "toast-inset": "1rem",
    "toast-step": "0.5rem",
    "toast-under-bar": "3.5rem",
    "toast-above-bar": "2.75rem",
    // the emulator: a key's highlight — hovered, a soft tint of the hue and a crisp thin edge over a hairline dark
    // halo (it reads on a silver cap as on a black one) and a faint glow; held, the cap sunk, a darkened tint and a
    // firmer edge; with the keyboard's focus, the edge alone, firmer, and the glow
    "hl-hover-fill": "color-mix(in oklab, var(--hl-colour) 16%, transparent)",
    "hl-hover-edge": "color-mix(in oklab, var(--hl-colour) 92%, transparent)",
    "hl-press-fill": "color-mix(in oklab, color-mix(in oklab, var(--hl-colour) 35%, black) 42%, transparent)",
    "hl-press-edge": "var(--hl-colour)",
    "hl-focus-edge": "var(--hl-colour)",
    // what a key's shade takes where the tints above cannot be had (a browser that cannot read their colour
    // functions): plain sRGB, a translucent darkening and a light edge — never an opaque block over the figures
    "hl-safe-fill": "rgb(0 0 0 / 32%)",
    "hl-safe-edge": "rgb(255 255 255 / 80%)",
    "hl-halo": "rgb(0 0 0 / 55%)",
    "hl-glow": "color-mix(in oklab, var(--hl-colour) 45%, transparent)",
    "hl-glow-radius": "3px",
    "hl-width": "1.25px",
    "hl-width-press": "1.75px",
    "hl-width-focus": "2px",
    "hl-fade": "120ms",
    "hl-fade-press": "40ms",
    // on a phone's display: a grey over whatever colour stands there, and the page's own words where it is dark
    "display-point": "rgb(110 110 110 / 24%)",
    "display-press": "rgb(90 90 90 / 42%)",
    "display-words": "rgb(255 255 255 / 78%)",
    "display-track": "rgb(255 255 255 / 18%)",
    // the vibra's look (the phone's edges buzzing while its motor runs): up as the motor starts, down a little slower as
    // it stops — a transition of its strength, at once under reduced motion —, and its buzz's beat, four steps of 40 ms
    // (each side whole in turn: about 6 Hz, a buzz the eye follows, not a flicker)
    "vibra-rise": "32ms",
    "vibra-fall": "45ms",
    "vibra-beat": "160ms",
  },
  // on a phone's width: a narrower pad, smaller pictures
  narrow: {
    "spacing-page-pad": "1rem",
    "spacing-picture-card": "7.5rem",
    "spacing-picture-head": "7rem",
  },
  // 0, not 0.01 ms: a layout read at once must see the new size
  reduced: {
    "dur-fast": "0ms",
    dur: "0ms",
    "dur-panel": "0ms",
    "dur-panel-out": "0ms",
    "dur-size": "0ms",
    "dur-linger": "0ms",
  },
  // the hue presets: the primary colour in each mode, with its words (≥ 4.5:1); Monolith's own is the signal blue
  hues: {
    blue: {
      light: { fill: "oklch(0.52 0.19 258)", text: "oklch(0.99 0 0)" },
      dark: { fill: "oklch(0.72 0.15 255)", text: "oklch(0.16 0.02 260)" },
    },
    violet: {
      light: { fill: "oklch(0.48 0.2 290)", text: "oklch(0.99 0 0)" },
      dark: { fill: "oklch(0.72 0.15 290)", text: "oklch(0.18 0.03 290)" },
    },
    emerald: {
      light: { fill: "oklch(0.46 0.11 160)", text: "oklch(0.99 0 0)" },
      dark: { fill: "oklch(0.76 0.15 160)", text: "oklch(0.18 0.03 160)" },
    },
    amber: {
      light: { fill: "oklch(0.48 0.12 60)", text: "oklch(0.99 0 0)" },
      dark: { fill: "oklch(0.8 0.15 75)", text: "oklch(0.2 0.03 75)" },
    },
    rose: {
      light: { fill: "oklch(0.5 0.2 15)", text: "oklch(0.99 0 0)" },
      dark: { fill: "oklch(0.72 0.17 15)", text: "oklch(0.18 0.03 15)" },
    },
    graphite: {
      light: { fill: "oklch(0.22 0.012 265)", text: "oklch(0.985 0 0)" },
      dark: { fill: "oklch(0.93 0.004 265)", text: "oklch(0.18 0.006 265)" },
    },
  },
});
