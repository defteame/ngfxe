// SPDX-License-Identifier: MPL-2.0
// The app shell's bars as drawn, one source for each bar and for the room they leave the stage (`./room.ts`'s `bars`,
// which "as large as fits" quotes before a stage is laid out): the top bar 48 px (`features/chrome/TopBar.tsx`); the
// status bar the small control's height, at least 32 px, the comfortable density's 40
// (`features/chrome/StatusBar.tsx`); a phone's bar a control's height (`features/phone/shell/PhoneStatusLine.tsx`), and
// when hidden only the safe area; each with the safe area at the window's edge beside it. Each bar takes its height's
// class from here (Tailwind reads the class as spelt here), and the room takes its pixels from the same lengths, never
// from the theme's `--chrome-top-bar`, `--chrome-status-bar` or `--chrome-phone-bar`, which no bar draws.

import { tokenPx } from "@ngfxe/ui-kit/tokens";
import { cn } from "@ngfxe/ui-kit/utils";
import { boxOf } from "@ngfxe/ui-kit/frame";

/** The top bar's height, in the spacing's steps (`--spacing`, a quarter of a rem: 12 are 48 px). */
export const TOP_STEPS = 12;

/** The least the status bar's height is, in the spacing's steps (8: 32 px). */
export const STATUS_STEPS = 8;

/** Each bar's height as its class, the safe area at its edge with it. */
export const BAR_HEIGHT = {
  top: "h-[calc(var(--spacing)*12+var(--safe-top))]",
  status: "h-[calc(max(var(--spacing)*8,var(--spacing-control-sm))+var(--safe-bottom))]",
  /** The status bar whose words may need a second line (a phone's window): as tall as they are, the bar at least. Two
   *  lines of the bar's type fit the room a page keeps for it (`STATUS_ROOM`). */
  statusGrows: "h-auto min-h-[calc(max(var(--spacing)*8,var(--spacing-control-sm))+var(--safe-bottom))]",
  line: "h-[calc(var(--spacing-control)+var(--safe-bottom))]",
  /** A phone's bar hidden: its row the home indicator's safe area alone, the stage taking the rest (a padding, the
   *  bar's face and tab standing absolute in it). */
  lineStowed: "pb-(--safe-bottom)",
} as const;

/** The phone's bar as a rail along the side of a page on its side: as wide as it is high under the stage, with the
 *  safe area at the glass's foot (`--rail-safe`, `../../features/phone/shell/PhoneBar.module.css`); hidden, all of the
 *  safe area at that side (`--rail-at`). */
export const BAR_LENGTHWISE = {
  room: "w-[calc(var(--spacing-control)+var(--rail-safe))]",
  stowed: "w-(--rail-at)",
} as const;

/** The room a page keeps for a status bar that comes and goes over its foot (`StatusBar`'s `over`), there whether or
 *  not the bar is: `end` under its content, the bar's height and a gap, so its last row stands clear of it; `into`
 *  under what a scroll into view brings, so a control the keyboard reaches does. The gap is also the room of the bar's
 *  second line (`BAR_HEIGHT.statusGrows`). */
export const STATUS_ROOM = {
  end: cn(
    "pb-[calc(max(var(--spacing)*8,var(--spacing-control-sm))+0.5rem+var(--safe-bottom))]",
    "@3xl/page:pb-[calc(max(var(--spacing)*8,var(--spacing-control-sm))+0.5rem+var(--safe-bottom))]",
  ),
  into: "scroll-pb-[calc(max(var(--spacing)*8,var(--spacing-control-sm))+0.5rem+var(--safe-bottom))]",
} as const;

/** The spacing's step in pixels: the page's `--spacing`, else a quarter of the root's type size (a document without
 *  Tailwind's stylesheet: a test's). */
function step(): number {
  const s = tokenPx("--spacing");
  if (Number.isFinite(s) && s > 0) return s;
  const rem =
    typeof document === "undefined" ? Number.NaN : parseFloat(getComputedStyle(document.documentElement).fontSize);
  return (Number.isFinite(rem) && rem > 0 ? rem : 16) / 4;
}

/** The bars' heights as drawn now, CSS pixels, without the safe areas: the top bar's, the status bar's (at the
 *  density's small control) and a phone's bar's (at its control). */
export function drawnBars(): { top: number; bottom: number; line: number } {
  const s = step();
  const sm = tokenPx("--spacing-control-sm");
  const control = tokenPx("--spacing-control");
  return {
    top: TOP_STEPS * s,
    bottom: Math.max(STATUS_STEPS * s, Number.isFinite(sm) ? sm : 0),
    line: Number.isFinite(control) ? control : 0,
  };
}

/** How far a menu opened from `trigger` in the top bar stands from it, CSS px, so it starts 4 px below the bar's edge
 *  whatever the trigger's height (the density's); 4 outside a bar. */
export function belowBar(trigger: Element | null): number {
  const bar = trigger?.closest("[data-top-bar]");
  if (!trigger || !bar) return 4;
  return Math.max(4, Math.round(boxOf(bar).bottom - boxOf(trigger).bottom) + 4);
}
