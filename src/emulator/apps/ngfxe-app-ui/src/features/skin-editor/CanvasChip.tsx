// SPDX-License-Identifier: MPL-2.0
// Words over the canvas, one look for all: a guide's gap, the radius beside its dot, the mirror's axis and marks, a
// box's size while it is drawn, the loupe's caption. Bordered in the role's colour (`./glyphs.ts`), placed in screen
// pixels, never taking a press.

import type { ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

import type { Data } from "./glyphs";

/** A chip's border by role: the marks' colours; the mirror's the darker partner border (3:1 on the chip's card);
 *  `warning` for a mark that needs attention, its words in that tone too. */
const ROLE = {
  point: "border-edit-point",
  control: "border-edit-control",
  guide: "border-edit-guide",
  mirror: "border-mirror-border",
  warning: "border-warning text-warning",
} as const;

export type ChipRole = keyof typeof ROLE;

/** Where the chip stands against its point: centred on it, above or below it (centred, from its left edge or to its
 *  right edge). */
const PLACE = {
  middle: "-translate-x-1/2 -translate-y-1/2",
  above: "-translate-x-1/2 -translate-y-full",
  "above-start": "-translate-y-full",
  "above-end": "-translate-x-full -translate-y-full",
  below: "-translate-x-1/2",
  "below-start": "",
  "below-end": "-translate-x-full",
} as const;

export type ChipPlace = keyof typeof PLACE;

/** A chip of words at the screen point `at`, placed against it by `place`. */
export function CanvasChip({
  at,
  role,
  place = "middle",
  data,
  children,
}: {
  at: readonly [number, number];
  role: ChipRole;
  place?: ChipPlace;
  data?: Data;
  children: ReactNode;
}) {
  return (
    <span
      className={cn(
        "pointer-events-none absolute rounded-sm border bg-card px-1 text-micro whitespace-nowrap text-foreground tabular-nums select-none",
        ROLE[role],
        PLACE[place],
      )}
      style={{ left: at[0], top: at[1] }}
      {...data}
    >
      {children}
    </span>
  );
}
