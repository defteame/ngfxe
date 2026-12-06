// SPDX-License-Identifier: MPL-2.0
// What helps the eye at close zoom: the pixel grid over a photo from 8:1 (`PIXEL_GRID_FROM`; never over an SVG
// picture), the loupe beside a finger's or pen's still press while a drag places a point (with what the drag reads as
// its caption), and the pointer's readout in picture pixels and millimetres, written straight into its element. Drawn
// by `./PixelGrid.tsx`, `./Loupe.tsx` and `./Readout.tsx`.

import { useEffect, useRef, useState } from "react";

import { dist } from "../../model/geom";
import type { Inset, Pair } from "./viewport";

/** Whether a view's picture is a photo, made of pixels (a drawing, an SVG picture, is not). */
export function rasterPicture(file: string): boolean {
  return file !== "" && !/\.svg$/i.test(file);
}

/** How long a press must stay still before the loupe shows, milliseconds, and how far it may stray meanwhile, screen
 *  pixels. */
const LOUPE_MS = 150;
const LOUPE_STILL_PX = 4;

/** The loupe's size across and how far above the pointer its middle stands, CSS pixels; how much it magnifies; the
 *  room its caption takes below it. */
export const LOUPE = { size: 120, above: 96, magnify: 3, caption: 24 } as const;

/** Where the loupe's caption stands across its disc: centred on it, or from its left or to its right edge where the
 *  disc stands near the room's edge (the caption can be wider than the disc). */
export type CaptionAlign = "middle" | "start" | "end";

/** Where the loupe's disc stands for a press at `at` on a canvas of `box`: above the press where the room the bars
 *  leave (`inset`) holds it and its caption above it, else below it (its caption below it), else beside it; inside
 *  that room. Its middle and its radius, screen pixels, whether its caption goes above it (never between the disc and
 *  the finger) and how it aligns with the disc, so it stays in the room too. */
export function loupeDisc(
  at: Pair,
  box: Pair,
  inset: Inset,
): { cx: number; cy: number; r: number; captionAbove: boolean; captionAlign: CaptionAlign } {
  const { size, above, caption } = LOUPE;
  const r = size / 2;
  const [left, right] = [inset.left + r, box[0] - inset.right - r];
  const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), Math.max(lo, hi));
  // within half a radius of the room's edge, the caption keeps to the disc's edge on that side
  const align = (cx: number): CaptionAlign => (cx >= right - r / 2 ? "end" : cx <= left + r / 2 ? "start" : "middle");
  const at2 = (cx: number, cy: number, captionAbove: boolean) => ({
    cx,
    cy,
    r,
    captionAbove,
    captionAlign: align(cx),
  });
  if (at[1] - above >= inset.top + r + caption) return at2(clamp(at[0], left, right), at[1] - above, true);
  const bottom = box[1] - inset.bottom - r - caption;
  if (at[1] + above <= bottom) return at2(clamp(at[0], left, right), at[1] + above, false);
  // neither above nor below: beside the press, on the side with more room
  const side = at[0] - left > right - at[0] ? at[0] - above : at[0] + above;
  return at2(clamp(side, left, right), clamp(at[1], inset.top + r, bottom), false);
}

/** Where the loupe is: the press's point in the canvas's own pixels; null, none shown. */
export type LoupeAt = Pair | null;

/** The loupe's state for the canvas: told of a press (`wanted`: one that places a point), its moves and its end, it
 *  shows itself once a finger's or a pen's press has been still long enough. */
export function useLoupe(): {
  at: LoupeAt;
  down: (kind: string, at: Pair, wanted?: boolean) => void;
  move: (at: Pair) => void;
  end: () => void;
} {
  const [at, setAt] = useState<LoupeAt>(null);
  const press = useRef<{ from: Pair; at: Pair; timer: ReturnType<typeof setTimeout> | null; shown: boolean } | null>(
    null,
  );
  const end = () => {
    const p = press.current;
    if (p?.timer != null) clearTimeout(p.timer);
    press.current = null;
    setAt(null);
  };
  useEffect(() => end, []);
  const arm = (from: Pair) => {
    const p = press.current;
    if (p === null) return;
    if (p.timer !== null) clearTimeout(p.timer);
    p.from = from;
    p.timer = setTimeout(() => {
      const q = press.current;
      if (q === null) return;
      q.shown = true;
      q.timer = null;
      setAt(q.at);
    }, LOUPE_MS);
  };
  return {
    at,
    down: (kind, point, wanted = true) => {
      end();
      if (!wanted || (kind !== "touch" && kind !== "pen")) return;
      press.current = { from: point, at: point, timer: null, shown: false };
      arm(point);
    },
    move: (point) => {
      const p = press.current;
      if (p === null) return;
      p.at = point;
      if (p.shown) setAt(point);
      // not still yet: the wait begins again from here
      else if (dist(point, p.from) > LOUPE_STILL_PX) arm(point);
    },
    end,
  };
}

/** The pointer's place in words: its pixels on the picture, and millimetres where the view has a scale (`mmPerPx`). */
export function readoutWords(p: Pair, mmPerPx: number | null): string {
  const px = `x ${p[0].toFixed(1)}, y ${p[1].toFixed(1)} px`;
  return mmPerPx === null ? px : `${px} · ${(p[0] * mmPerPx).toFixed(1)}, ${(p[1] * mmPerPx).toFixed(1)} mm`;
}

/** A shape's size being drawn in words: its pixels on the picture, and millimetres where the view has a scale. */
export function sizeWords(w: number, h: number, mmPerPx: number | null): string {
  const px = `${String(Math.round(w))} × ${String(Math.round(h))} px`;
  return mmPerPx === null ? px : `${px} · ${(w * mmPerPx).toFixed(1)} × ${(h * mmPerPx).toFixed(1)} mm`;
}
