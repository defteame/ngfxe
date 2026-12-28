// SPDX-License-Identifier: MPL-2.0
// How the running phone's page is laid out (`docs/architecture/ui.md`, the shells): one answer, `shellLayout`, from the
// kit's layout model (`@ngfxe/ui-kit/layout`: density, pointers, the window's class and orientation), the window's size
// and the host. This is the one place the app decides it: `./ShellProvider.tsx` keeps it current, and a shell's parts
// read it there, never the media queries.
//
// - **The shell**: in the desktop app always the desktop's. In a browser: the phone's on a phone-shaped window
//   (controls at the stage's foot, the menu a sheet); the tablet's on a larger window under a finger alone (no pointer
//   that hovers, no fine one, whatever density is chosen; rail and panel as a sidebar, the top bar's menus as sheets);
//   else the desktop's (a hovering or a fine pointer: the top bar's menus, rail and panel, status bar). The rail's words
//   and the panel's width follow the density, the one chosen where there is one.
// - **The menu's mode**: beside the stage (expanded or its rail) from 1024 px; its rail, with the expanded menu a
//   sheet, from 640 × 480; else the sheet alone, as always in the phone's shell.
// - **What the bars hold** at the window's width: the desktop's status bar (`barShape`) and the phone's bar
//   (`lineShape`, upright and turned).
// - **phoneShaped**: the kit layout's `viewport === "phone"` (under 640 px wide, or under 500 px tall under a finger),
//   in any host. The phone shell uses it in a browser, and the skin editor is read-only there.
// - **The phone's own window** (the phone's shell; an installed app there is immersive by default), **turned** (wider
//   than tall: the controls aside), **a finger's pointer** (the stage's controls 44 px) and **a finger's alone** (no
//   hovering or fine pointer: the phone's sheet holds the key map under its ⋯). No query reveals a keyboard, so a phone
//   with a keyboard but no fine pointer counts as a finger's alone.

import type { Layout } from "@ngfxe/ui-kit/layout";

/** A shell of the running phone's page. */
export type Shell = "desktop" | "tablet" | "phone";

/** Where the page runs: a browser, or the desktop app's window. */
export type Host = "web" | "desktop";

/** A window's size, CSS pixels (its layout viewport's). */
export interface Area {
  width: number;
  height: number;
}

/** The running phone's menu (widths from the theme: `--chrome-rail`, `--chrome-panel`, `--chrome-panel-wide`): the
 *  least window width for the panel beside the stage (narrower, the rail stands there and the panel is a sheet), the
 *  least width and height for the rail (smaller, the top bar's toggle opens the sheet), the least width for the
 *  comfortable density's wider panel (narrower, the stage keeps its room at 1024 × 768), and the least width for it
 *  under either density (a wide window's stage has room to spare beside the phone). */
export const MENU = { dockFrom: 1024, railFrom: 640, railTall: 480, wideFrom: 1280, wideAllFrom: 1440 } as const;

/** How the menu stands in a window: beside the stage (expanded or as its rail, the person's choice), as its rail with
 *  the expanded menu a sheet over the page, or as that sheet alone. */
export type MenuMode = "dock" | "rail" | "sheet";

/** How the menu stands in a window of this size (outside the phone's shell, whose menu is a sheet). */
export function menuMode(windowWidth: number, windowHeight = Infinity): MenuMode {
  if (windowWidth >= MENU.dockFrom) return "dock";
  return windowWidth >= MENU.railFrom && windowHeight >= MENU.railTall ? "rail" : "sheet";
}

/** Whether the panel takes its wider width (`--chrome-panel-wide`): the comfortable density in a window
 *  `MENU.wideFrom` wide or more, either density from `MENU.wideAllFrom`. */
export function widePanel(density: Layout["density"], windowWidth: number): boolean {
  return windowWidth >= (density === "comfortable" ? MENU.wideFrom : MENU.wideAllFrom);
}

/** The panel's width as a length (its rail's included). */
export function panelWidth(wide: boolean): string {
  return wide ? "var(--chrome-panel-wide)" : "var(--chrome-panel)";
}

/** What the status bar holds of the phone's status (`../../features/phone/meters/StatusItems.tsx`), dropped in this
 *  order as the window narrows. The hint is cut short first, taking the room the items leave. */
export interface BarShape {
  /** The machine's steps, beside its time. */
  steps: boolean;
  /** The cell's name, beside the network's bars. */
  cell: boolean;
  /** The indicators' values (a light's level, the vibra on or off, what sounds), beside their signs. */
  levels: boolean;
  /** LIVE with what is live (else the word alone: the mark itself is never dropped). */
  live: boolean;
  /** The DSP's word beside its sign, and the speed's words whole (else its figure). */
  words: boolean;
  /** The machine's time. */
  clock: boolean;
  /** The network's bars, and the sound's sign. */
  network: boolean;
  sound: boolean;
  /** The icons of the controls beside the status (their words always stay). */
  icons: boolean;
  /** The hint (a phone's window has the status alone: the hint is the menus' there). */
  hint: boolean;
  /** The size control whole at the bar's end, its steps beside its words (else folded into its one button). */
  size: boolean;
}

/** The least window width, CSS pixels, for each thing in the status bar (`barShape`) beside the stage's controls:
 *  measured so the items fit with the hint's first 120 px readable (comfortable density under 1024 px, compact from
 *  there; 1280: all; 1024: all but the steps; the size control folded under 960). */
export const BAR = {
  steps: 1200,
  cell: 1024,
  size: 960,
  levels: 880,
  live: 880,
  words: 760,
  clock: 740,
  hint: 600,
} as const;

/** What the status bar drops where the table's shape for the width does not fit its room
 *  (`../../features/phone/shell/useBarFit.ts`): in the table's order, except the size control (at the bar's end) and
 *  the hint (the state's word always stays). */
export const BAR_FIT = [
  "steps",
  "cell",
  "levels",
  "live",
  "words",
  "clock",
] as const satisfies readonly (keyof BarShape)[];

/** `shape` with its first `n` held items in `BAR_FIT`'s order dropped (what it does not hold is not counted). */
export function barShapeLess(shape: BarShape, n: number): BarShape {
  if (n <= 0) return shape;
  const out = { ...shape };
  let left = n;
  for (const k of BAR_FIT) {
    if (left === 0) break;
    if (out[k]) {
      out[k] = false;
      left--;
    }
  }
  return out;
}

/** How many items `shape` can drop (those of `BAR_FIT` it holds): the most passes a fit ever takes, one item each. */
export function barDropsLeft(shape: BarShape): number {
  return BAR_FIT.filter((k) => shape[k]).length;
}

/** What the status bar holds in a window of this width. */
export function barShape(windowWidth: number): BarShape {
  return {
    steps: windowWidth >= BAR.steps,
    cell: windowWidth >= BAR.cell,
    levels: windowWidth >= BAR.levels,
    live: windowWidth >= BAR.live,
    words: windowWidth >= BAR.words,
    clock: windowWidth >= BAR.clock,
    network: true,
    sound: true,
    icons: true,
    hint: windowWidth >= BAR.hint,
    size: windowWidth >= BAR.size,
  };
}

/** The least window width, CSS pixels, for the time and the cell's name in the phone's bar on a phone's window
 *  (`../../features/phone/shell/PhoneStatusLine.tsx`): the speed, the network's bars and the sound always fit beside
 *  View, Menu and ⌄ (320 px); the time from 460, the name from 560. */
export const LINE = { clock: 460, cell: 560 } as const;

/** The same beside a third control (Open or Close, on a phone that opens), which takes `third` of the bar: the sound
 *  gives way first, then the network's bars; below `icons` the controls are their words alone, so the speed stays. */
export const LINE_MORE = { third: 71, icons: 340, network: 386, sound: 432 } as const;

/** What the phone's bar holds of the meters in a window of this width (`side`: all of them, packed over the controls on
 *  a turned window; `more`: beside a third control): their signs and figures, never their long words. */
export function lineShape(windowWidth: number, side = false, more = false): BarShape {
  const width = more ? windowWidth - LINE_MORE.third : windowWidth;
  const all = side || !more;
  return {
    steps: false,
    cell: side || width >= LINE.cell,
    levels: false,
    live: false,
    words: false,
    clock: side || width >= LINE.clock,
    network: all || windowWidth >= LINE_MORE.network,
    sound: all || windowWidth >= LINE_MORE.sound,
    icons: all || windowWidth >= LINE_MORE.icons,
    hint: false,
    size: false,
  };
}

/** Whether a layout's window is phone-shaped: the kit layout's `viewport` is `phone`, whatever the host. */
export function phoneShaped(l: Pick<Layout, "viewport">): boolean {
  return l.viewport === "phone";
}

/** The shell a layout asks for in a host (always the desktop's in the desktop app's window). */
export function shellOf(l: Pick<Layout, "viewport" | "pointer" | "density">, host: Host): Shell {
  if (host === "desktop") return "desktop";
  if (phoneShaped(l)) return "phone";
  return !l.pointer.hover && !l.pointer.fine ? "tablet" : "desktop";
}

/** Whether the page's pointers are a finger's alone: the primary coarse, none that hovers, no fine one. */
export function fingerOnly(p: Layout["pointer"]): boolean {
  return p.coarse && !p.hover && !p.fine;
}

/** The page as its shell lays it out. */
export interface ShellLayout {
  shell: Shell;
  /** How the menu stands. */
  menu: MenuMode;
  /** What the desktop's status bar holds. */
  bar: BarShape;
  /** What the phone's bar holds upright, and turned on its side (its meters packed over the controls). */
  line: BarShape;
  lineSide: BarShape;
  /** The phone's bar upright beside a third control (a phone that opens). */
  lineMore: BarShape;
  /** A phone-shaped window (`phoneShaped`), whatever the host and the shell drawn. */
  phoneShaped: boolean;
  /** A phone's own window (the phone's shell). */
  phoneWindow: boolean;
  /** The phone's shell on a window turned on its side: its controls aside, no bar under the stage. */
  turned: boolean;
  /** The primary pointer is a finger's: what floats on the stage takes a finger's size. */
  coarse: boolean;
  /** A finger's pointer alone: the primary coarse, none that hovers, no fine one. */
  fingerOnly: boolean;
  /** The density the controls are drawn in (the layout model's). */
  density: Layout["density"];
  /** The panel takes its wider width (`widePanel`). */
  widePanel: boolean;
}

/** How the page is laid out for a layout, a window size and a host; `shell` is the shell drawn where it is not yet the
 *  one asked for (a change waiting: `./ShellProvider.tsx`). */
export function shellLayout(layout: Layout, size: Area, host: Host, shell: Shell = shellOf(layout, host)): ShellLayout {
  const phone = shell === "phone";
  return {
    shell,
    menu: phone ? "sheet" : menuMode(size.width, size.height),
    bar: barShape(size.width),
    line: lineShape(size.width),
    lineSide: lineShape(size.width, true),
    lineMore: lineShape(size.width, false, true),
    phoneShaped: phoneShaped(layout),
    phoneWindow: phone,
    turned: phone && layout.orientation === "landscape",
    coarse: layout.pointer.coarse,
    fingerOnly: fingerOnly(layout.pointer),
    density: layout.density,
    widePanel: widePanel(layout.density, size.width),
  };
}

/** How the shell's bars stand: over the stage while the immersive view is on (`immersive`; away unless back for a
 *  while, `peek`), else in their rows. The phone's own bar can be hidden to its toggle (`collapsed`: upright, its face
 *  slides down and its row goes to the stage but for the safe area; turned, the status and controls fade beside the
 *  toggle), in the phone's shell only and never in the immersive view. Every bar moves the same way: a transform, with
 *  the toggle where it stands. */
export interface Bars {
  at: "in" | "over";
  away: boolean;
  stowed: boolean;
}

export function barsOf(shell: Shell, s: { immersive: boolean; peek: boolean; collapsed: boolean }): Bars {
  return {
    at: s.immersive ? "over" : "in",
    away: s.immersive && !s.peek,
    stowed: shell === "phone" && s.collapsed && !s.immersive,
  };
}
