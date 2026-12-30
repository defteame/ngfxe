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
//   (`./line.ts`'s `lineShape`), by the length of the edge it lies on.
// - **phoneShaped**: the kit layout's `viewport === "phone"` (under 640 px wide, or under 500 px tall under a finger),
//   in any host. The phone shell uses it in a browser, and the skin editor is read-only there.
// - **The phone's own window** (the phone's shell), **turned** (wider
//   than tall: its bar along the side), **a finger's pointer** (the stage's controls 44 px) and **a finger's alone** (no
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
  /** The words of a development build's diagnostics mark, beside its sign. */
  mark: boolean;
  /** The network's name, beside its bars. */
  cell: boolean;
  /** LIVE with what is live (else the word alone: the mark itself is never dropped). */
  live: boolean;
  /** The words of a gateway that fails, beside its sign. */
  relay: boolean;
  /** The DSP's word beside its sign, and the speed's words whole (else its figure). */
  words: boolean;
  /** The speed's sign beside its figure. */
  gauge: boolean;
  /** The speed. */
  speed: boolean;
  /** The network's bars. */
  network: boolean;
  /** The words of *Not saved* (else its sign). */
  unsaved: boolean;
  /** The hint (a phone's window has the status alone: the hint is the menus' there). */
  hint: boolean;
  /** The size control whole at the bar's end, its steps beside its words (else folded into its one button). */
  size: boolean;
}

/** The least window width, CSS pixels, for each thing in the status bar (`barShape`) beside the stage's controls:
 *  measured so an ordinary phone's items fit beside the hint's floor (11rem) in the comfortable density, the roomier
 *  one (820: all; the size control folded under 760, which gives the rest 92 px). The words of a development build's
 *  mark want more: with less room they would go, and the items move, as a camera comes into use. */
export const BAR = {
  mark: 1024,
  cell: 820,
  size: 760,
  live: 680,
  relay: 680,
  words: 620,
  hint: 600,
} as const;

/** What the status bar drops where the table's shape for the width does not fit its room
 *  (`../../features/phone/shell/useBarFit.ts`), in this order: first the words of what comes and goes, which stands
 *  before the other items, so none of them moves for it. Never the size control (at the bar's end) and the hint (the
 *  state's word always stays). */
export const BAR_FIT = ["live", "relay", "mark", "cell", "words"] as const satisfies readonly (keyof BarShape)[];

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
    mark: windowWidth >= BAR.mark,
    cell: windowWidth >= BAR.cell,
    live: windowWidth >= BAR.live,
    relay: windowWidth >= BAR.relay,
    words: windowWidth >= BAR.words,
    gauge: true,
    speed: true,
    network: true,
    unsaved: true,
    hint: windowWidth >= BAR.hint,
    size: windowWidth >= BAR.size,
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
  /** How long the edge is that the phone's bar lies on, CSS pixels: the page's width, or the height of one that lies on
   *  its side. */
  barEdge: number;
  /** A phone-shaped window (`phoneShaped`), whatever the host and the shell drawn. */
  phoneShaped: boolean;
  /** A phone's own window (the phone's shell). */
  phoneWindow: boolean;
  /** The phone's shell on a window turned on its side: its bar along the side, none under the stage. */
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
  // the phone's bar stands at the glass's own foot: along the side of a page that lies on its side
  const turned = phone && layout.orientation === "landscape";
  return {
    shell,
    menu: phone ? "sheet" : menuMode(size.width, size.height),
    bar: barShape(size.width),
    barEdge: turned ? size.height : size.width,
    phoneShaped: phoneShaped(layout),
    phoneWindow: phone,
    turned,
    coarse: layout.pointer.coarse,
    fingerOnly: fingerOnly(layout.pointer),
    density: layout.density,
    widePanel: widePanel(layout.density, size.width),
  };
}

/** How the page has its bars, and what their one arrow does (`../../features/phone/shell/BarCorner.tsx`). */
export interface Bars {
  /** In their rows, the stage between them; hidden, the stage has the whole window. */
  shown: boolean;
  /** The arrow stands in the corner: always on a phone's window, on a larger one in full screen. */
  arrow: boolean;
  /** What the arrow says is kept in this browser; else it holds until the full screen ends or the device turns. */
  kept: boolean;
  /** The phone has the screen to itself: a notice that is no error waits (`ToastRoom.quiet`). */
  quiet: boolean;
}

/** What decides it. */
export interface BarsAsk {
  /** The person's full screen: on a phone's window the browser's own. */
  full: boolean;
  /** A phone held on its side lies so with the page, on a phone's window. */
  lying: boolean;
  /** What the arrow said in the full screen, or since the device was turned; null: nothing yet. */
  said: boolean | null;
  /** The bar of a phone's window hidden, the choice that is kept. */
  collapsed: boolean;
}

/** The one rule for every bar. Full screen, and a phone held on its side, begin with the bars hidden; any other page has
 *  them, on a phone's window as the person last left them. A bar that comes takes its row whatever the page is, so it
 *  never covers anything of the phone. */
export function barsOf(shell: Shell, { full, lying, said, collapsed }: BarsAsk): Bars {
  const phone = shell === "phone";
  const alone = full || lying;
  const shown = alone ? (said ?? false) : !(phone && collapsed);
  return {
    shown,
    arrow: phone || full,
    kept: !alone,
    quiet: alone && !shown,
  };
}
