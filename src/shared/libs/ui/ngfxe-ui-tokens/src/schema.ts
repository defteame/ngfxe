// SPDX-License-Identifier: MPL-2.0
// The token contract (`docs/architecture/ui.md#the-tokens`): every name a theme gives a value to, what it is for and
// what it changes with. The kit and the apps read these names alone; a theme package (`@ngfxe/theme-<id>`) gives each
// a value (`./theme.ts`), and the compiler (`./compile.ts`) writes them out as CSS. A name is added here first, then in
// every theme (the completeness check holds them to it).
//
// - Axis: `fixed` (one value), or changing with the colour `mode` (light, dark) or the `density` (comfortable: a finger
//   or a narrow window; compact: a fine pointer on a window 1,024 px wide or more). A fixed token may also take a value
//   under 640 px (`narrow`: the pages' pad and pictures) or under reduced motion (`reduced`: the UI motion durations).
// - Role (colours), for the checks. The chrome is neutral: a `surface`, `text`, `line`, `fill` or `overlay` has no
//   chroma in any theme or mode. Colour is for the marks alone: the `accent` (the primary action, focus, the selection,
//   links; the hue presets change these and nothing else), the `status` marks and the phone's `stage`.
// - Utility: the Tailwind name the kit's contract maps to the token (`@theme inline reference`: the utility reads the
//   variable), so `bg-card`, `text-body` or `h-control` read the theme.
// - Ext: an app's own token (the emulator's stage and menu well, the studio's regions).
// - Default: a value the contract gives (a literal, or another token's by `var()`), so a theme may leave the token out.

/** The axes a token's value changes along. */
export type Axis = "fixed" | "mode" | "density";

/** What a colour is (the checks read it). */
export type Role =
  "surface" | "text" | "line" | "fill" | "overlay" | "shadow" | "accent" | "status" | "focus" | "stage" | "data";

/** What a token holds. */
export type Kind =
  | "colour"
  | "length"
  | "duration"
  | "easing"
  | "shadow"
  | "number"
  | "font"
  | "weight"
  | "tracking"
  | "blend"
  | "z"
  | "keyword";

/** The groups a theme's tokens are listed in (the gallery and the docs read them in this order). */
export const GROUPS = [
  "colour",
  "elevation",
  "type",
  "control",
  "page",
  "chrome",
  "radius",
  "motion",
  "layer",
  "state",
  "toast",
  "emulator",
  "studio",
  "catalog",
] as const;
export type Group = (typeof GROUPS)[number];

/** The apps with tokens of their own, each written to its own contract (`contract.<app>.css`). */
export const EXTS = ["emulator", "studio", "catalog"] as const;
export type Ext = (typeof EXTS)[number];

/** A token's entry in the contract. */
export interface TokenSpec {
  readonly group: Group;
  readonly axis: Axis;
  readonly kind: Kind;
  readonly role?: Role;
  /** The `@theme` name the kit's contract maps to it (its utilities), if any. */
  readonly utility?: string;
  /** It may take a value of its own on a window under 640 px wide. */
  readonly narrow?: true;
  /** It takes a value of its own under reduced motion. */
  readonly reduced?: true;
  /** It takes a value of its own in the compact density where a finger can touch too (a touch laptop). */
  readonly touch?: true;
  /** A control's height (the computed audit reads these). */
  readonly height?: true;
  /** An app's own token. */
  readonly ext?: Ext;
  /** The value a theme that gives none has (on each of its axis's maps): a literal, or another token's by `var()`. */
  readonly default?: string;
  /** What it is for. */
  readonly doc: string;
}

const colour = (role: Role, doc: string) =>
  ({ group: "colour", axis: "mode", kind: "colour", role, doc, utility: "color" }) as const;
const plainColour = (role: Role, doc: string) =>
  ({ group: "colour", axis: "mode", kind: "colour", role, doc }) as const;
const textSize = (doc: string) => ({ group: "type", axis: "density", kind: "length", doc, utility: "text" }) as const;
const textLine = (doc: string) => ({ group: "type", axis: "density", kind: "length", doc }) as const;
const pageText = (doc: string) => ({ group: "type", axis: "fixed", kind: "length", doc, utility: "text" }) as const;
const pageLine = (doc: string) => ({ group: "type", axis: "fixed", kind: "length", doc }) as const;
const control = <E extends { height?: true; touch?: true }>(doc: string, extra: E = {} as E) =>
  ({ group: "control", axis: "density", kind: "length", doc, utility: "spacing", ...extra }) as const;
const page = <E extends { narrow?: true; height?: true }>(doc: string, extra: E = {} as E) =>
  ({ group: "page", axis: "fixed", kind: "length", doc, utility: "spacing", ...extra }) as const;
const chrome = (doc: string) =>
  ({ group: "chrome", axis: "fixed", kind: "length", doc, utility: "spacing-chrome" }) as const;
const emu = <const S extends Omit<TokenSpec, "ext" | "group">>(spec: S) =>
  ({ ...spec, group: "emulator", ext: "emulator" }) as const;
const studio = <const S extends Omit<TokenSpec, "ext" | "group">>(spec: S) =>
  ({ ...spec, group: "studio", ext: "studio" }) as const;
const catalog = <const S extends Omit<TokenSpec, "ext" | "group">>(spec: S) =>
  ({ ...spec, group: "catalog", ext: "catalog" }) as const;
/** A mark of the skin editor's: one colour in every theme, mode and hue (its value the contract's own). */
const edit = <const V extends string>(value: V, doc: string) =>
  emu({ axis: "fixed", kind: "colour", role: "data", utility: "color", default: value, doc });

/** Every token, by its name (the custom property's, without its two dashes). */
export const TOKENS = {
  // — colour: three surfaces and a floating one, two quiet fills, the words, three lines, the scrim (all neutral) —
  background: colour("surface", "the chrome's ground: the page, the bars"),
  foreground: colour("text", "the text"),
  card: colour("surface", "a raised surface: a card, a field, a control's ground"),
  "card-foreground": colour("text", "the text on a card"),
  popover: colour("surface", "a floating surface: a menu, a dialog, a toast"),
  "popover-foreground": colour("text", "the text on a floating surface"),
  secondary: colour("surface", "a secondary button's fill"),
  "secondary-foreground": colour("text", "a secondary button's words"),
  muted: colour("surface", "a quiet fill: a track, a well, a placeholder"),
  "muted-foreground": colour("text", "the secondary words: a note, a label, a hint"),
  "faint-foreground": colour(
    "text",
    "the faint level: a rule, a quiet mark, an unchecked box's edge (3:1); never words",
  ),
  hover: colour("fill", "the step under the pointer, laid over any rest fill (1.12 to 1.18:1 on its ground)"),
  "hover-foreground": colour("text", "the words on the hover fill"),
  pressed: colour("fill", "the step while held, one past the hover's"),
  // the running phone's menu well: the same steps, held to its darker ground
  "menu-hover": { ...colour("fill", "the hover step on the menu's well"), default: "var(--hover)" },
  "menu-pressed": { ...colour("fill", "the pressed step on the menu's well"), default: "var(--pressed)" },
  // a card's steps lie on its own fill, the same on every surface (the well's rows' steps are not a card's)
  "card-hover": { ...colour("fill", "the hover step on a clickable card's own fill"), default: "var(--hover)" },
  "card-pressed": { ...colour("fill", "the pressed step on a clickable card's own fill"), default: "var(--pressed)" },
  // an item on a track (a segment, a tab) takes its step over the track's tint, so a little less of the words
  "track-hover": {
    ...colour("fill", "the hover step on an item in a track (a segment, a tab), laid over the track's tint"),
    default: "var(--hover)",
  },
  // the quiet fill: the words' colour, a little of it, so it shows the same step on every surface (the page, a card, a
  // dialog, the well)
  tint: {
    ...colour("fill", "a quiet fill on any surface: a secondary button, a track, an empty row, a code block"),
    default: "color-mix(in oklab, var(--foreground) 6%, transparent)",
  },
  "tint-hover": {
    ...colour("fill", "the quiet fill under the pointer"),
    default: "color-mix(in oklab, var(--foreground) 10%, transparent)",
  },
  "tint-pressed": {
    ...colour("fill", "the quiet fill while held"),
    default: "color-mix(in oklab, var(--foreground) 14%, transparent)",
  },
  thumb: colour("surface", "a segmented control's or a tab strip's chosen thumb"),
  // navigation takes no hue: the section or page a menu shows and the row chosen in a tree are marked with the words'
  // colour alone, laid over their ground firmly enough that a dark rail shows it (`STEPS`)
  "nav-current": {
    ...colour("fill", "the section or page shown, in a side menu or a bar's links, and a tree's chosen row"),
    default: "color-mix(in oklab, var(--foreground) 12%, transparent)",
  },
  glass: {
    ...colour("surface", "a cluster floating over the stage: the card's, a little of the stage through it"),
    default: "color-mix(in oklab, var(--card) 90%, transparent)",
  },
  knob: { ...colour("surface", "a switch's knob on its track when off"), default: "oklch(1 0 0)" },
  // a switch's track when off under the pointer: the field's edge colour a step toward the words
  "switch-hover": {
    ...colour("fill", "a switch's track when off, under the pointer"),
    default: "color-mix(in oklab, var(--input), var(--foreground) 8%)",
  },
  "switch-pressed": {
    ...colour("fill", "a switch's track when off, held"),
    default: "color-mix(in oklab, var(--input), var(--foreground) 15%)",
  },
  underline: {
    ...colour("line", "a link's underline at rest (the words' colour, a little of it)"),
    default: "color-mix(in oklab, var(--foreground) 40%, transparent)",
  },
  choice: colour("surface", "a check box's and a radio button's ground"),
  border: colour("line", "the hairline: a divider, a container's or a card's edge"),
  edge: colour("line", "a floating surface's edge, and the hairlines at 2x"),
  // the strong line: a line tab's line under the pointer, a sheet's grip (a card's edge takes `--card-edge-hover`)
  "edge-hover": {
    ...colour("line", "the strong line: a line tab's line under the pointer, a sheet's grip"),
    default: "color-mix(in oklab, var(--foreground) 14%, var(--border))",
  },
  // a clickable card's edge under the pointer: the floating edge, one step up from the hairline, no more than its fill's
  // step, so a hovered card reads calm
  "card-edge-hover": {
    ...colour("line", "a clickable card's edge under the pointer"),
    default: "var(--edge)",
  },
  input: colour("line", "a field's edge: an input's, a select's, a check box's, a radio button's"),
  // a field's edge under the pointer, beside its fill's step: a step of the words, no more than the fill's (a check's
  // and a radio's edge, their only hover, take the secondary words instead)
  "input-hover": {
    ...colour("line", "a field's edge under the pointer"),
    default: "color-mix(in oklab, var(--input), var(--foreground) 8%)",
  },
  "control-edge": colour("line", "the hairline's tone under a labelled control's name, kept for pages that name it"),
  scrim: plainColour("overlay", "under a dialog: the page dimmed"),
  // — colour: the marks, the only colour in the chrome —
  primary: colour("accent", "the primary action, on and checked (the hue)"),
  "primary-foreground": colour("accent", "the words on the primary action"),
  ring: colour("focus", "the focus ring (the hue)"),
  selected: colour("accent", "a chosen value's tint"),
  "selected-border": colour("accent", "a chosen value's line"),
  // what is chosen to act on: selected text, the skin editor's marquee; the editor's blue, the same under every hue
  selection: {
    ...colour("accent", "selected text's ground, and the skin editor's marquee"),
    default: "color-mix(in oklab, var(--edit-point) 28%, transparent)",
  },
  "selected-card": {
    ...colour("accent", "a chosen card's fill: the selection's tint on the card's own"),
    default: "color-mix(in oklab, var(--primary) 7%, var(--card))",
  },
  // a floating surface's cards stand on its own fill: the tint's share there is its own, so that a chosen card's
  // secondary words keep their ratio on it
  "selected-popover": {
    ...colour("accent", "a chosen card's fill in a dialog, a sheet or a popover: the tint on the popover's own"),
    default: "color-mix(in oklab, var(--primary) 7%, var(--popover))",
  },
  // the primary action's fill under the pointer and held: its own words' colour laid over it, a little (the same step
  // in every hue and mode, 1.12 to 1.18:1 and 1.16 to 1.3:1, `STEPS`)
  "primary-hover": {
    ...colour("accent", "the primary action under the pointer"),
    default: "color-mix(in oklab, var(--primary), var(--primary-foreground) 6%)",
  },
  "primary-pressed": {
    ...colour("accent", "the primary action held"),
    default: "color-mix(in oklab, var(--primary), var(--primary-foreground) 11%)",
  },
  // each tone's derived variants, the same way for every tone: its tint (a callout's, a badge's fill), its line
  "primary-tint": {
    ...colour("accent", "the hue's tint: an informing callout's or badge's fill"),
    default: "color-mix(in oklab, var(--primary) 12%, transparent)",
  },
  "primary-edge": {
    ...colour("accent", "the hue's quiet line: an informing callout's or badge's edge"),
    default: "color-mix(in oklab, var(--primary) 30%, transparent)",
  },
  destructive: colour("status", "what loses something"),
  "destructive-foreground": colour("status", "the words on a destructive action"),
  "destructive-hover": {
    ...colour("status", "the destructive action under the pointer"),
    default: "color-mix(in oklab, var(--destructive), var(--destructive-foreground) 6%)",
  },
  "destructive-pressed": {
    ...colour("status", "the destructive action held"),
    default: "color-mix(in oklab, var(--destructive), var(--destructive-foreground) 10%)",
  },
  "destructive-tint": {
    ...colour("status", "the destructive tone's tint: a soft destructive button's fill, a callout's"),
    default: "color-mix(in oklab, var(--destructive) 12%, transparent)",
  },
  "destructive-tint-hover": {
    ...colour("status", "the destructive tint under the pointer"),
    default: "color-mix(in oklab, var(--destructive) 20%, transparent)",
  },
  "destructive-tint-pressed": {
    ...colour("status", "the destructive tint held"),
    default: "color-mix(in oklab, var(--destructive) 24%, transparent)",
  },
  "destructive-edge": {
    ...colour("status", "the destructive tone's quiet line: a callout's, a badge's, a losing choice's edge"),
    default: "color-mix(in oklab, var(--destructive) 30%, transparent)",
  },
  "destructive-text-hover": {
    ...colour("status", "destructive words under the pointer and held: a step toward the words' colour"),
    default: "color-mix(in oklab, var(--destructive), var(--foreground) 25%)",
  },
  success: colour("status", "kept, done"),
  "success-tint": {
    ...colour("status", "the success tone's tint"),
    default: "color-mix(in oklab, var(--success) 12%, transparent)",
  },
  "success-edge": {
    ...colour("status", "the success tone's quiet line"),
    default: "color-mix(in oklab, var(--success) 30%, transparent)",
  },
  warning: colour("status", "a warning"),
  "warning-tint": {
    ...colour("status", "the warning tone's tint"),
    default: "color-mix(in oklab, var(--warning) 12%, transparent)",
  },
  "warning-edge": {
    ...colour("status", "the warning tone's quiet line"),
    default: "color-mix(in oklab, var(--warning) 30%, transparent)",
  },
  live: colour("status", "a live source (the camera, the microphone): holds white words in both modes"),
  "live-foreground": colour("status", "the words on a live mark"),
  "status-live": colour("status", "a state's mark: running, connected, on"),
  "status-warn": colour("status", "a state's mark: paused, waiting, a warning"),
  "status-quiet": colour("status", "a state's mark: stopped, idle, nothing to say"),
  "status-error": colour("status", "a state's mark: failed"),
  "hue-default": {
    group: "colour",
    axis: "fixed",
    kind: "keyword",
    default: "blue",
    doc: "the hue preset a page has where the person chose none (one of the presets' ids)",
  },
  // — elevation: one soft shadow under what floats (none under a control or a card) —
  "shadow-menu": {
    group: "elevation",
    axis: "mode",
    kind: "shadow",
    role: "shadow",
    utility: "shadow",
    doc: "under a floating surface with its own edge: a menu, a popover card",
  },
  "shadow-overlay": {
    group: "elevation",
    axis: "mode",
    kind: "shadow",
    role: "shadow",
    utility: "shadow",
    doc: "under a dialog, a sheet, an action sheet",
  },
  "shadow-float": {
    group: "elevation",
    axis: "mode",
    kind: "shadow",
    role: "shadow",
    utility: "shadow",
    doc: "under a control or a toast floating on the page: the menu's shadow, its edge the floating edge",
  },
  "shadow-sheet": {
    group: "elevation",
    axis: "mode",
    kind: "shadow",
    role: "shadow",
    utility: "shadow",
    doc: "under a sheet a finger drags: the overlay's shadow, its edge the floating edge",
  },
  "shadow-thumb": {
    group: "elevation",
    axis: "mode",
    kind: "shadow",
    role: "shadow",
    utility: "shadow",
    doc: "the lift of a chosen thumb, a switch's knob and the immersive view's pill",
  },
  // — type: the roles that follow the density —
  "text-micro": textSize("a badge's, a key's, a tooltip's words"),
  "text-micro--line-height": textLine("its line"),
  "text-note": textSize("a row's second line, what a section holds, the status, a meter's figures"),
  "text-note--line-height": textLine("its line"),
  "text-body": textSize("the text, a control's words, a field's label, a row's title"),
  "text-body--line-height": textLine("its line"),
  "text-field": textSize("what is typed (16 px under a finger: iOS zooms into a smaller one)"),
  "text-field--line-height": textLine("its line"),
  "text-title": textSize("a dialog's, a sheet's, a panel's title"),
  "text-title--line-height": textLine("its line"),
  "text-section-title": textSize("a part's heading in a dialog, a panel or a page"),
  "text-section-title--line-height": textLine("its line"),
  "text-card-title": textSize("a gallery card's title (Home's models, the skins)"),
  "text-card-title--line-height": textLine("its line"),
  "text-label": textSize("a section's label and a menu's group"),
  "text-label--line-height": textLine("its line"),
  // — type: the page's title, one size in both densities —
  "text-page-title": pageText("a page's title (a model's page, Try it's)"),
  "text-page-title--line-height": pageLine("its line"),
  "tracking-label": { group: "type", axis: "fixed", kind: "tracking", utility: "tracking", doc: "a section label's" },
  "tracking-tight": { group: "type", axis: "fixed", kind: "tracking", utility: "tracking", doc: "a title's" },
  "font-weight-normal": { group: "type", axis: "fixed", kind: "weight", utility: "font-weight", doc: "the text" },
  "font-weight-medium": {
    group: "type",
    axis: "fixed",
    kind: "weight",
    utility: "font-weight",
    doc: "a label, an emphasis",
  },
  "font-weight-control": {
    group: "type",
    axis: "fixed",
    kind: "weight",
    utility: "font-weight",
    doc: "a control's words, a menu's item, a row's label",
  },
  "font-weight-strong": {
    group: "type",
    axis: "fixed",
    kind: "weight",
    utility: "font-weight",
    default: "500",
    doc: "what stands out among its peers: the current tab, a chosen segment or row, the primary action's words",
  },
  "font-weight-semibold": { group: "type", axis: "fixed", kind: "weight", utility: "font-weight", doc: "a heading" },
  "font-sans": { group: "type", axis: "fixed", kind: "font", utility: "font", doc: "the text's and a control's face" },
  "font-mono": { group: "type", axis: "fixed", kind: "font", utility: "font", doc: "code's and a section label's" },
  "font-heading": { group: "type", axis: "fixed", kind: "font", utility: "font", doc: "a heading's face" },
  "font-label": {
    group: "type",
    axis: "fixed",
    kind: "font",
    utility: "font",
    default: "var(--font-mono)",
    doc: "a section label's and a menu group's face",
  },
  "label-case": {
    group: "type",
    axis: "fixed",
    kind: "keyword",
    default: "uppercase",
    doc: "a section label's and a menu group's case (`text-transform`: uppercase, none, …)",
  },
  // — the controls' sizes, which follow the density —
  "spacing-control-sm": control("a small control's height", { height: true }),
  "spacing-control": control("a control's height", { height: true }),
  "spacing-control-lg": control("a large control's height", { height: true }),
  "spacing-card": control("a control of two lines' height", { height: true }),
  "spacing-input": control("a field's height", { height: true }),
  "spacing-icon": control("an icon"),
  "spacing-icon-sm": control("a control's icon"),
  "spacing-icon-xs": control("a small icon"),
  "spacing-row-y": control("a row's block padding"),
  "spacing-row-x": control("a row's inline padding"),
  "spacing-gap": control("the gap in a control's group"),
  "spacing-gap-lg": control("a larger gap"),
  "spacing-pad": control("a panel's padding"),
  "spacing-badge": control("a badge's height", { height: true }),
  "spacing-switch-w": control("a switch's width"),
  "spacing-switch-h": control("a switch's height", { height: true }),
  "spacing-thumb": control("a switch's thumb"),
  "spacing-check": control("a check box's and a radio button's size", { height: true }),
  "spacing-target": control("a target a finger or a pointer takes alone", { height: true }),
  "spacing-indent": control("one level of a tree, or of a group in a list"),
  "spacing-hit": control("the invisible hit area round a small control", { touch: true }),
  "spacing-hit-text": {
    ...control("an inline text link's hit band above and below its line: a target less the note's line, halved", {
      touch: true,
    }),
    default: "max(0px, (var(--spacing-target) - var(--text-note--line-height)) / 2)",
  },
  "spacing-form-label": control("a settings row's label column, in two columns"),
  "spacing-form-gap": control("the gap between a form's rows"),
  "spacing-field": control("a choice's width in a settings row of two columns"),
  "spacing-field-lead": {
    ...control("a text-first control's lead (a check's words, a value): a field's height less the body's line, halved"),
    default: "calc((var(--spacing-input) - var(--text-body--line-height)) / 2)",
  },
  "icon-stroke": {
    group: "control",
    axis: "fixed",
    kind: "number",
    default: "1.5",
    doc: "an icon's stroke, in the icon's own units (lucide's, drawn at 2; one drawn at another width on purpose keeps it)",
  },
  // — the pages' rhythm: the same in both densities —
  "spacing-finger": page("a finger's target, 44 px whatever the density: a hit area under a coarse pointer", {
    height: true,
  }),
  "spacing-page-max": page("a page's widest"),
  "spacing-page-narrow": page("a narrow page's widest"),
  "spacing-page-pad": page("a page's pad", { narrow: true }),
  "spacing-page-gap": page("the room between a page's sections"),
  "spacing-section-gap": page("the room under a section's label"),
  "spacing-grid-min": page("a grid's least column"),
  "spacing-grid-gap": page("a grid's gap"),
  "spacing-card-gap": page("the gap in a card"),
  "spacing-picture-card": page("a card's picture", { narrow: true }),
  "spacing-picture-head": page("a page head's picture", { narrow: true }),
  "spacing-picture-row": page("a row's picture"),
  "spacing-row-page": page("a page's row", { height: true }),
  "spacing-row-image": page("an image's row", { height: true }),
  "spacing-tab-page": page("a page's tab", { height: true }),
  "spacing-meter": page("a status bar's meter", { height: true }),
  "spacing-bar-field": page("a bar's one field (the Commands field): one height in both densities", { height: true }),
  // — the chrome's sizes (the shells' room) —
  "chrome-top-bar": chrome("the top bar's height"),
  "chrome-status-bar": chrome("the desktop's status bar's height"),
  "chrome-phone-bar": chrome("the phone's bar's height"),
  "chrome-rail": {
    group: "chrome",
    axis: "density",
    kind: "length",
    utility: "spacing-chrome",
    doc: "the rail's width (comfortable: room for a word under each icon)",
  },
  "chrome-panel": chrome("the side panel's width, its rail's included"),
  "chrome-panel-wide": chrome("the side panel's width in a wide window (the comfortable density's from 1280 px)"),
  "panel-head": {
    group: "chrome",
    axis: "density",
    kind: "length",
    utility: "spacing-chrome",
    default: "var(--spacing-control-lg)",
    doc: "a panel's head and the rail's toggle block beside it: one height",
  },
  "chrome-inset": chrome("the corner's inset: a control on the stage from its edges"),
  // — radii —
  radius: { group: "radius", axis: "fixed", kind: "length", doc: "the base radius" },
  "radius-sm": { group: "radius", axis: "fixed", kind: "length", utility: "radius", doc: "a badge, a key" },
  "radius-md": { group: "radius", axis: "fixed", kind: "length", utility: "radius", doc: "a control" },
  "radius-lg": { group: "radius", axis: "fixed", kind: "length", utility: "radius", doc: "a card, a menu" },
  "radius-xl": { group: "radius", axis: "fixed", kind: "length", utility: "radius", doc: "a dialog, a sheet" },
  // — motion: durations (0 under reduced motion) and curves —
  "dur-fast": { group: "motion", axis: "fixed", kind: "duration", reduced: true, doc: "a colour's change" },
  dur: { group: "motion", axis: "fixed", kind: "duration", reduced: true, doc: "a press, a thumb" },
  "dur-panel": { group: "motion", axis: "fixed", kind: "duration", reduced: true, doc: "a panel in" },
  "dur-panel-out": { group: "motion", axis: "fixed", kind: "duration", reduced: true, doc: "a panel out" },
  "dur-size": { group: "motion", axis: "fixed", kind: "duration", reduced: true, doc: "the phone's size step" },
  "dur-linger": {
    group: "motion",
    axis: "fixed",
    kind: "duration",
    reduced: true,
    doc: "a changed row's highlight fading",
  },
  "dur-reveal": {
    group: "motion",
    axis: "fixed",
    kind: "duration",
    default: "2.6s",
    doc: "a page's own entrance, drawn in once on load (the landing's phone; a page shows it only where no reduced motion is asked)",
  },
  "ease-out": { group: "motion", axis: "fixed", kind: "easing", utility: "ease", doc: "in: quick out" },
  "ease-in": { group: "motion", axis: "fixed", kind: "easing", utility: "ease", doc: "out: quick in" },
  "ease-spring": { group: "motion", axis: "fixed", kind: "easing", utility: "ease", doc: "a sheet, a dialog in" },
  "default-transition-duration": {
    group: "motion",
    axis: "fixed",
    kind: "duration",
    utility: "default-transition-duration",
    doc: "a transition's when a class names none",
  },
  "default-transition-timing-function": {
    group: "motion",
    axis: "fixed",
    kind: "easing",
    utility: "default-transition-timing-function",
    doc: "a transition's curve when a class names none",
  },
  // — layers —
  "z-base": { group: "layer", axis: "fixed", kind: "z", doc: "the page" },
  "z-raised": {
    group: "layer",
    axis: "fixed",
    kind: "z",
    doc: "what stands on the stage: a card, a corner's controls",
  },
  "z-chrome": { group: "layer", axis: "fixed", kind: "z", doc: "the bars over the stage, a floating notice" },
  "z-popover": { group: "layer", axis: "fixed", kind: "z", doc: "a menu, a tooltip" },
  "z-overlay": { group: "layer", axis: "fixed", kind: "z", doc: "a dialog, a sheet and their scrim" },
  "z-toast": { group: "layer", axis: "fixed", kind: "z", doc: "over everything: a toast, the page's drop target" },
  // — states —
  "opacity-disabled": { group: "state", axis: "fixed", kind: "number", doc: "a control that cannot act" },
  "focus-width": { group: "state", axis: "fixed", kind: "length", doc: "the focus ring's width" },
  "focus-offset": {
    group: "state",
    axis: "fixed",
    kind: "length",
    doc: "the ring on a control's own edge: over its line, or round its fill, one line",
  },
  "focus-offset-apart": {
    group: "state",
    axis: "fixed",
    kind: "length",
    doc: "the ring apart from a fill in its own hue (a primary button, a checked box, a switch), the ground between",
  },
  "focus-offset-inset": { group: "state", axis: "fixed", kind: "length", doc: "the ring inside a row or a menu item" },
  // — the toasts' lane —
  "toast-width": { group: "toast", axis: "fixed", kind: "length", doc: "a toast's width" },
  "toast-width-narrow": { group: "toast", axis: "fixed", kind: "length", doc: "its width in a narrow lane" },
  "toast-height": { group: "toast", axis: "fixed", kind: "length", doc: "a toast's tallest" },
  "toast-band": { group: "toast", axis: "fixed", kind: "length", doc: "a toast of one line, in a bar's band" },
  "toast-inset": { group: "toast", axis: "fixed", kind: "length", doc: "a lane's inset from what it keeps clear of" },
  "toast-step": { group: "toast", axis: "fixed", kind: "length", doc: "the lane's search step" },
  "toast-under-bar": { group: "toast", axis: "fixed", kind: "length", doc: "under the top bar (a finger's page)" },
  "toast-above-bar": { group: "toast", axis: "fixed", kind: "length", doc: "over the status bar (a pointer's page)" },

  // — the emulator's own: the running phone's menu well, its stage, a key's highlight, the status bar's lamps —
  "menu-bar": emu({ axis: "mode", kind: "colour", role: "surface", doc: "the menu's headers' surface" }),
  "menu-well": emu({ axis: "mode", kind: "colour", role: "surface", doc: "the open section's well" }),
  "menu-control": emu({ axis: "mode", kind: "colour", role: "surface", doc: "a control in the well" }),
  "menu-muted": emu({ axis: "mode", kind: "colour", role: "text", doc: "the secondary words in the well" }),
  "menu-faint": emu({
    axis: "mode",
    kind: "colour",
    role: "line",
    doc: "the faint level in the well and on the stage: a field's edge, a quiet mark",
  }),
  "menu-selected-border": emu({
    axis: "mode",
    kind: "colour",
    role: "accent",
    doc: "a chosen value's line in the well",
  }),
  "menu-shade": emu({ axis: "mode", kind: "colour", role: "shadow", doc: "the well's edge shadow" }),
  stage: emu({ axis: "mode", kind: "colour", role: "stage", utility: "color", doc: "the stage's ground" }),
  "stage-glow": emu({ axis: "mode", kind: "colour", role: "stage", utility: "color", doc: "the stage's light" }),
  "stage-floor": emu({ axis: "mode", kind: "colour", role: "stage", doc: "the floor's contact shadow" }),
  "stage-ambient": emu({ axis: "mode", kind: "number", doc: "the screen's light's level on the stage" }),
  "stage-ambient-lift": emu({ axis: "mode", kind: "number", doc: "a dim colour's lift in that light" }),
  "stage-dither-add": emu({ axis: "mode", kind: "blend", doc: "the dither's blend on the stage" }),
  "shadow-phone": emu({ axis: "mode", kind: "shadow", role: "stage", doc: "the phone's shadow" }),
  "shadow-photo-blur": emu({ axis: "mode", kind: "length", doc: "a picture look's shadow's blur" }),
  "shadow-photo-y": emu({ axis: "mode", kind: "length", doc: "its drop" }),
  "shadow-photo-opacity": emu({ axis: "mode", kind: "number", doc: "its strength" }),
  // the drawn phone (the Generic look): flat and quiet, in the theme's own colours — each a semantic token's unless a
  // theme gives its own; a Generic skin's palette sets them for its phone alone
  "drawn-body": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default: "var(--card)",
    doc: "the drawn phone's body: the raised surface",
  }),
  "drawn-line": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default: "var(--edge)",
    doc: "its outline, the screen frame's, and the earpiece and the mic",
  }),
  "drawn-glass": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default: "var(--background)",
    doc: "the screen's frame round the display",
  }),
  "drawn-key": emu({ axis: "mode", kind: "colour", role: "stage", default: "var(--muted)", doc: "a key's cap" }),
  "drawn-key-line": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default: "var(--border)",
    doc: "a key's outline",
  }),
  "drawn-key-hover": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default: "var(--hover)",
    doc: "a key's cap under the pointer",
  }),
  "drawn-key-pressed": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default: "var(--pressed)",
    doc: "a key's cap while held",
  }),
  "drawn-symbol": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default: "var(--muted-foreground)",
    doc: "what is printed on a key: a figure, a mark, a handset, a chevron",
  }),
  "drawn-symbol-faint": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default: "var(--muted-foreground)",
    doc: "a key's letters (smaller than its figure, not fainter: words at 4.5:1)",
  }),
  "drawn-symbol-lit": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default: "var(--foreground)",
    doc: "what is printed on a key under the keypad's light, at its level",
  }),
  "drawn-side-line": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default: "var(--faint-foreground)",
    doc: "a side key's and the top key's outline: the faint level (3:1 on the stage)",
  }),
  "drawn-own": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default: "color-mix(in oklab, var(--foreground) 6%, var(--drawn-key))",
    doc: "a key of the page's own among a phone's large ones: their grey",
  }),
  "drawn-own-sign": emu({
    axis: "mode",
    kind: "colour",
    role: "stage",
    default:
      "color-mix(in oklab, var(--primary) 60%, color-mix(in oklab, var(--foreground) 62%, color-mix(in oklab, var(--foreground) 6%, var(--drawn-key))))",
    doc: "the small sign beside its word, which says that it is the page's: the accent, softened to the keys' second print",
  }),
  "drawn-focus": emu({
    axis: "mode",
    kind: "colour",
    role: "focus",
    default: "var(--ring)",
    doc: "a key's mark with the keyboard's focus: the accent, a line",
  }),
  "drawn-stroke": emu({
    axis: "fixed",
    kind: "length",
    default: "1px",
    doc: "the drawn phone's one outline weight (drawn whole device pixels, crisp at every size)",
  }),
  "drawn-corner": emu({
    axis: "fixed",
    kind: "length",
    default: "var(--radius)",
    doc: "the drawn phone's corners: they scale with it from the default theme's base radius (0.5 rem: its small corners); 0, square",
  }),
  "font-drawn": emu({
    axis: "fixed",
    kind: "font",
    default: "var(--font-sans)",
    doc: "the drawn phone's lettering: the text's face unless the theme gives its own",
  }),
  "focus-glow": emu({
    axis: "mode",
    kind: "colour",
    role: "focus",
    doc: "where typing goes: the glow round the phone",
  }),
  "focus-glow-level": emu({ axis: "mode", kind: "number", doc: "its strength given by the pointer" }),
  "focus-glow-level-keys": emu({ axis: "mode", kind: "number", doc: "its strength given by the keyboard" }),
  "hl-colour": emu({ axis: "mode", kind: "colour", role: "focus", doc: "a key's highlight" }),
  "hl-hover-fill": emu({ axis: "fixed", kind: "colour", role: "focus", doc: "a hovered key's tint" }),
  "hl-hover-edge": emu({ axis: "fixed", kind: "colour", role: "focus", doc: "its edge" }),
  "hl-press-fill": emu({ axis: "fixed", kind: "colour", role: "focus", doc: "a held key's tint" }),
  "hl-press-edge": emu({ axis: "fixed", kind: "colour", role: "focus", doc: "its edge" }),
  "hl-focus-edge": emu({ axis: "fixed", kind: "colour", role: "focus", doc: "a focused key's edge" }),
  "hl-safe-fill": emu({
    axis: "fixed",
    kind: "colour",
    role: "stage",
    doc: "a key's tint where its own cannot be had (plain sRGB, translucent)",
  }),
  "hl-safe-edge": emu({ axis: "fixed", kind: "colour", role: "stage", doc: "its edge (plain sRGB)" }),
  "hl-halo": emu({ axis: "fixed", kind: "colour", role: "stage", doc: "the dark halo under an edge" }),
  "hl-glow": emu({ axis: "fixed", kind: "colour", role: "focus", doc: "the faint glow" }),
  "hl-glow-radius": emu({ axis: "fixed", kind: "length", doc: "its reach" }),
  "hl-width": emu({ axis: "fixed", kind: "length", doc: "a hovered key's edge" }),
  "hl-width-press": emu({ axis: "fixed", kind: "length", doc: "a held key's edge" }),
  "hl-width-focus": emu({ axis: "fixed", kind: "length", doc: "a focused key's edge" }),
  "hl-fade": emu({ axis: "fixed", kind: "duration", doc: "a highlight's fade" }),
  "hl-fade-press": emu({ axis: "fixed", kind: "duration", doc: "a press's" }),
  "display-point": emu({
    axis: "fixed",
    kind: "colour",
    role: "stage",
    doc: "a word of the phone's display under the pointer: a shade over whatever the phone shows there",
  }),
  "display-press": emu({ axis: "fixed", kind: "colour", role: "stage", doc: "the same while it is held" }),
  "display-words": emu({ axis: "fixed", kind: "colour", role: "stage", doc: "the page's words in a dark display" }),
  "display-track": emu({ axis: "fixed", kind: "colour", role: "stage", doc: "the ground of a bar in one" }),
  "vibra-rise": emu({ axis: "fixed", kind: "duration", doc: "the vibra's look coming up as its motor starts" }),
  "vibra-fall": emu({ axis: "fixed", kind: "duration", doc: "and going as it stops" }),
  "vibra-beat": emu({ axis: "fixed", kind: "duration", doc: "its buzz's beat while the motor runs (four steps)" }),
  "mirror-border": emu({
    axis: "mode",
    kind: "colour",
    role: "data",
    utility: "color",
    doc: "the mirror's teal as a line in the chrome (a mirror partner's row): 3:1 on the panels",
  }),
  "lamp-light": emu({ axis: "mode", kind: "colour", role: "status", doc: "the status bar's light lamp" }),
  "lamp-keys": emu({ axis: "mode", kind: "colour", role: "status", doc: "the keys' lamp" }),
  "lamp-vibra": emu({ axis: "mode", kind: "colour", role: "status", doc: "the vibration's lamp" }),
  "lamp-sound": emu({ axis: "mode", kind: "colour", role: "status", doc: "the sound's lamp" }),
  // the skin editor's marks: one colour a role, the same in every theme, mode and hue (a point never looks like a
  // handle under any accent), each mark and line cased in a dark and a light rim so that it reads on any picture
  "edit-point": edit(
    "oklch(0.64 0.18 252)",
    "points, the outline being edited, the rubber band, a selected shape: blue",
  ),
  "edit-control": edit("oklch(0.76 0.16 58)", "what shapes an outline: handles and their lines, radius dots: orange"),
  "edit-mirror": edit("oklch(0.74 0.12 190)", "the mirror: its axis, a partner's ghost, a point's image: teal"),
  "edit-guide": edit("oklch(0.66 0.24 350)", "snapping: a guide, its target, its gap's chip: magenta"),
  "edit-finding": edit("oklch(0.62 0.21 27)", "a finding of the check on the canvas: its ring and its badge: red"),
  "edit-rim-dark": edit("oklch(0.16 0 0)", "a mark's and a line's dark rim"),
  "edit-rim-light": edit("oklch(0.98 0 0)", "a mark's light rim, and a mark's fill while it is not selected"),
  "edit-layer-key": edit("oklch(0.94 0.01 252)", "a key's or a cap's outline at rest (solid)"),
  "edit-layer-screen": edit("oklch(0.76 0.15 150)", "a screen's outline (dashed 2 3)"),
  "edit-layer-light": edit("oklch(0.88 0.15 95)", "a light's outline (dotted 1 3)"),
  "edit-layer-plain": edit("oklch(0.86 0 0)", "the frame's outline (dashed 6 4) and a move's (8 3 2 3)"),

  // — the firmware studio's own: a privacy class above private, the die map's regions —
  privacy: studio({
    axis: "mode",
    kind: "colour",
    role: "status",
    utility: "color",
    doc: "a privacy class above private",
  }),
  "region-mcu": studio({ axis: "mode", kind: "colour", role: "data", doc: "the die map: the MCU's region" }),
  "region-hole": studio({ axis: "mode", kind: "colour", role: "data", doc: "a hole" }),
  "region-ppm": studio({ axis: "mode", kind: "colour", role: "data", doc: "the PPM's" }),
  "region-ucp": studio({ axis: "mode", kind: "colour", role: "data", doc: "the UCP's" }),
  "region-pmm": studio({ axis: "mode", kind: "colour", role: "data", doc: "the PMM's" }),
  "region-sectors": studio({ axis: "mode", kind: "colour", role: "data", doc: "a sector store's" }),
  "region-erased": studio({ axis: "mode", kind: "colour", role: "data", doc: "erased flash" }),
  "region-data": studio({ axis: "mode", kind: "colour", role: "data", doc: "data" }),

  // — the catalog browser's own —
  "catalog-picture": catalog({
    axis: "mode",
    kind: "colour",
    role: "stage",
    utility: "color",
    doc: "the ground behind a product's photo (no text stands on it)",
  }),
} as const satisfies Record<string, TokenSpec>;

export type TokenName = keyof typeof TOKENS;
type Spec<N extends TokenName> = (typeof TOKENS)[N];

/** The names on each axis, and those that take a narrow, a reduced or a touch value. */
export type ModeToken = { [N in TokenName]: Spec<N>["axis"] extends "mode" ? N : never }[TokenName];
export type DensityToken = { [N in TokenName]: Spec<N>["axis"] extends "density" ? N : never }[TokenName];
export type FixedToken = { [N in TokenName]: Spec<N>["axis"] extends "fixed" ? N : never }[TokenName];
export type NarrowToken = { [N in TokenName]: Spec<N> extends { narrow: true } ? N : never }[TokenName];
export type ReducedToken = { [N in TokenName]: Spec<N> extends { reduced: true } ? N : never }[TokenName];
export type TouchToken = { [N in TokenName]: Spec<N> extends { touch: true } ? N : never }[TokenName];
/** The names the contract gives a value of its own (a theme may leave them out). */
export type DefaultedToken = { [N in TokenName]: Spec<N> extends { default: string } ? N : never }[TokenName];

/** Every token's name, in the contract's order. */
export const TOKEN_NAMES = Object.keys(TOKENS) as TokenName[];

/** A token's entry. */
export function spec(name: TokenName): TokenSpec {
  return TOKENS[name];
}

/** The hue presets: the accent's colour, each in both modes (a theme's own, where the person chose none, its
 *  `--hue-default`). */
export const HUES = ["blue", "violet", "emerald", "amber", "rose", "graphite"] as const;
export type HueId = (typeof HUES)[number];

/** The colour modes a page can be in (the system's resolves to one of them). */
export const MODES = ["light", "dark"] as const;
export type ModeId = (typeof MODES)[number];

/** The conditions the compiler writes: breakpoints and pointers are the kit's, never a theme's. */
export const CONDITIONS = {
  /** compact: a fine pointer there and a window 1024 px wide or more */
  compact: "(any-pointer: fine) and (min-width: 1024px)",
  /** compact where a finger can touch too: a touch laptop's controls keep a 44 px hit area */
  touchCompact: "(any-pointer: fine) and (min-width: 1024px) and (any-pointer: coarse)",
  /** the pages' rhythm on a phone's width */
  narrow: "(max-width: 639.98px)",
  /** the system's dark */
  systemDark: "(prefers-color-scheme: dark)",
  reduced: "(prefers-reduced-motion: reduce)",
} as const;

/**
 * The contrast every pair must hold (WCAG 2): words on their ground 4.5:1 (AA); a field's edge, the faint level, a
 * chosen value's line and a state's mark 3:1 (a control's boundary, 1.4.11). `text` is the words or the line;
 * `ground` may be a list: it on each.
 */
/** A ground: a token on the page, or `top@base`, a translucent fill laid over a surface (the tint over the well). */
export type ContrastGround = ModeToken | `${ModeToken}@${string}`;

export const CONTRAST: readonly { text: ModeToken; ground: readonly ContrastGround[]; min: number }[] = [
  {
    text: "foreground",
    ground: [
      "background",
      "card",
      "popover",
      "muted",
      "hover",
      "pressed",
      "tint-pressed",
      "nav-current",
      // a tree's chosen row in a panel, and in one opened over the canvas
      "nav-current@card",
      "nav-current@popover",
    ],
    min: 4.5,
  },
  { text: "card-foreground", ground: ["card"], min: 4.5 },
  { text: "popover-foreground", ground: ["popover"], min: 4.5 },
  { text: "secondary-foreground", ground: ["secondary"], min: 4.5 },
  { text: "hover-foreground", ground: ["hover"], min: 4.5 },
  {
    text: "muted-foreground",
    ground: ["background", "card", "popover", "muted", "hover", "pressed", "tint"],
    min: 4.5,
  },
  { text: "primary-foreground", ground: ["primary"], min: 4.5 },
  // the accent's own words (a quiet button that is to be found now)
  { text: "primary", ground: ["background", "card", "popover"], min: 4.5 },
  { text: "destructive-foreground", ground: ["destructive"], min: 4.5 },
  { text: "live-foreground", ground: ["live"], min: 4.5 },
  { text: "faint-foreground", ground: ["background", "card", "popover"], min: 3 },
  { text: "input", ground: ["background", "card", "popover"], min: 3 },
  { text: "selected-border", ground: ["background", "card", "popover"], min: 3 },
  { text: "ring", ground: ["background", "card", "popover"], min: 3 },
  { text: "destructive", ground: ["background", "card", "popover", "destructive-tint"], min: 4.5 },
  { text: "success", ground: ["background", "card", "popover", "success-tint"], min: 4.5 },
  { text: "warning", ground: ["background", "card", "popover", "warning-tint"], min: 4.5 },
  {
    text: "foreground",
    ground: ["selected-card", "selected-popover", "selected", "primary-tint", "selection"],
    min: 4.5,
  },
  { text: "muted-foreground", ground: ["selected-card", "selected-popover", "destructive-tint"], min: 4.5 },
  // the well's secondary words on the quiet tint laid over the well (a segment's track, an empty row)
  { text: "menu-muted", ground: ["tint@menu-well", "tint@menu-control"], min: 4.5 },
  // a quiet badge's words (the tint) on a row lit while its menu is open, on a card and on the page
  { text: "muted-foreground", ground: ["muted@hover@card", "muted@hover@background"], min: 4.5 },
  { text: "primary-foreground", ground: ["primary-hover", "primary-pressed"], min: 4.5 },
  { text: "destructive-foreground", ground: ["destructive-hover", "destructive-pressed"], min: 4.5 },
  { text: "destructive-text-hover", ground: ["destructive-tint-hover", "destructive-tint-pressed"], min: 4.5 },
  { text: "status-quiet", ground: ["background", "card", "popover"], min: 3 },
  { text: "mirror-border", ground: ["background", "card", "popover", "hover", "pressed"], min: 3 },
  { text: "drawn-symbol", ground: ["drawn-key"], min: 4.5 },
  { text: "drawn-symbol-faint", ground: ["drawn-key"], min: 4.5 },
  { text: "drawn-side-line", ground: ["stage"], min: 3 },
  { text: "drawn-own-sign", ground: ["drawn-own"], min: 4.5 },
];

/**
 * The state steps: a state's fill on each ground against the rest it replaces (`rest`, laid on the same ground; none:
 * the bare ground), held between `min` and `max` (WCAG's ratio of the two composites). Hover is one calm step the eye
 * catches on every surface, never as loud as a chosen fill; held, one step past it. A row's step lies on the ground
 * under it (the menu's well has its own, being darker), a card's on its own fill. A held step names the hover it
 * stands past (`past`): under a mouse a press starts from the hover, so the step between them is all a click shows, and
 * it is at least `PRESS_PAST` on every ground, alike on every kind of control.
 */
export const STEPS: readonly {
  step: ModeToken;
  rest?: ModeToken;
  /** laid over its rest (an item on a track) rather than in its place */
  over?: boolean;
  /** the hover this held step stands past, by `PRESS_PAST` or more */
  past?: ModeToken;
  ground: readonly ModeToken[];
  min: number;
  max: number;
}[] = [
  { step: "hover", ground: ["background", "card", "popover"], min: 1.12, max: 1.18 },
  { step: "pressed", past: "hover", ground: ["background", "card", "popover"], min: 1.16, max: 1.3 },
  { step: "card-hover", ground: ["card", "menu-control", "popover"], min: 1.12, max: 1.18 },
  // a card's and a field's edges step with their fill, no more than it
  { step: "card-edge-hover", rest: "border", ground: ["card", "menu-control", "popover"], min: 1.1, max: 1.18 },
  { step: "input-hover", rest: "input", ground: ["background", "card", "popover"], min: 1.1, max: 1.18 },
  { step: "card-pressed", past: "card-hover", ground: ["card", "menu-control", "popover"], min: 1.16, max: 1.3 },
  { step: "tint-hover", rest: "tint", ground: ["background", "card", "popover"], min: 1.12, max: 1.18 },
  {
    step: "tint-pressed",
    rest: "tint",
    past: "tint-hover",
    ground: ["background", "card", "popover"],
    min: 1.16,
    max: 1.3,
  },
  {
    step: "pressed",
    rest: "tint",
    over: true,
    past: "track-hover",
    ground: ["background", "card", "popover"],
    min: 1.16,
    max: 1.3,
  },
  {
    step: "track-hover",
    rest: "tint",
    over: true,
    ground: ["background", "card", "popover", "menu-well", "menu-control"],
    min: 1.12,
    max: 1.18,
  },
  { step: "switch-hover", rest: "input", ground: ["background", "card", "popover"], min: 1.12, max: 1.18 },
  {
    step: "switch-pressed",
    rest: "input",
    past: "switch-hover",
    ground: ["background", "card", "popover"],
    min: 1.16,
    max: 1.3,
  },
  // a chosen value's tint, on a row and on a card, in every hue: a step the eye sees on each mode's grounds (a dark
  // ground swallows a tint a light one shows), never a fill
  { step: "selected", ground: ["background", "card", "popover"], min: 1.1, max: 1.6 },
  { step: "selected-card", rest: "card", ground: ["card"], min: 1.1, max: 1.6 },
  { step: "selected-popover", rest: "popover", ground: ["popover"], min: 1.1, max: 1.6 },
  // the section or page shown in a menu, the row chosen in a tree: no line and no hue say it, so the fill is a firmer
  // step than a hover's
  { step: "nav-current", ground: ["background", "card", "popover", "menu-bar"], min: 1.25, max: 1.6 },
  // the filled actions' steps: their own words' colour laid over their fill, the same tier as every other hover
  { step: "primary-hover", rest: "primary", ground: ["background", "card", "popover"], min: 1.12, max: 1.18 },
  {
    step: "primary-pressed",
    rest: "primary",
    past: "primary-hover",
    ground: ["background", "card", "popover"],
    min: 1.16,
    max: 1.3,
  },
  { step: "destructive-hover", rest: "destructive", ground: ["background", "card", "popover"], min: 1.12, max: 1.18 },
  {
    step: "destructive-pressed",
    rest: "destructive",
    past: "destructive-hover",
    ground: ["background", "card", "popover"],
    min: 1.16,
    max: 1.3,
  },
  {
    step: "destructive-tint-hover",
    rest: "destructive-tint",
    ground: ["background", "card", "popover"],
    min: 1.12,
    max: 1.18,
  },
  {
    step: "destructive-tint-pressed",
    rest: "destructive-tint",
    past: "destructive-tint-hover",
    ground: ["background", "card", "popover"],
    min: 1.16,
    max: 1.3,
  },
  { step: "menu-hover", ground: ["menu-well"], min: 1.12, max: 1.18 },
  { step: "menu-pressed", past: "menu-hover", ground: ["menu-well"], min: 1.16, max: 1.3 },
];

/** A held step at least this past its hover (`STEPS`' `past`): a click under a mouse shows. */
export const PRESS_PAST = 1.08;

/**
 * The surfaces that give what stands on them tokens of their own (the kit's `data-surface`): each its grounds (its own
 * and its controls'), and each token it declares again with another's value. A pair `CONTRAST` holds on the page's
 * ground is held on these grounds too, with the surface's tokens. A custom property resolves where it is declared, so
 * a token derived from one declared again here is declared again too.
 */
export const SURFACES = {
  /** The running phone's menu well: its controls on the control's surface. */
  well: {
    ground: ["menu-well", "menu-control"],
    tokens: {
      card: "menu-control",
      "muted-foreground": "menu-muted",
      "faint-foreground": "menu-faint",
      input: "menu-faint",
      "status-quiet": "menu-faint",
      "selected-border": "menu-selected-border",
      hover: "menu-hover",
      pressed: "menu-pressed",
    },
  },
  /** The phone's stage, for a control floating on it. */
  stage: {
    ground: ["stage"],
    tokens: {
      "faint-foreground": "menu-faint",
      input: "menu-faint",
      "status-quiet": "menu-faint",
      "drawn-side-line": "menu-faint",
    },
  },
} as const satisfies Record<
  string,
  { ground: readonly ModeToken[]; tokens: Readonly<Partial<Record<ModeToken, ModeToken>>> }
>;

/** The roles held to no chroma: the neutral chrome. */
export const NEUTRAL_ROLES: readonly Role[] = ["surface", "text", "line", "fill", "overlay"];

/** How little chroma (OKLab's) counts as none: under a thousandth, invisible on any screen. */
export const CHROMA_EPSILON = 0.001;
