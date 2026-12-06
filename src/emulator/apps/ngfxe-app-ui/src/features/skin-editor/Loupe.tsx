// SPDX-License-Identifier: MPL-2.0
// The loupe under a finger's still press (`./pixels.ts`).

import { CanvasChip, type ChipPlace, type ChipRole } from "./CanvasChip";
import type { Data } from "./glyphs";
import { LOUPE, loupeDisc, type CaptionAlign, type LoupeAt } from "./pixels";
import type { Inset, Pair } from "./viewport";

/** The caption's place against its point, above or below the disc, by its alignment with it. */
const CAPTION_PLACE: Record<"above" | "below", Record<CaptionAlign, ChipPlace>> = {
  above: { middle: "above", start: "above-start", end: "above-end" },
  below: { middle: "below", start: "below-start", end: "below-end" },
};

/** The loupe at `at`, over a canvas of `box` whose bars cover `inset`, drawn from the group `source` (the picture and
 *  its outlines, not the marks: `<use>` draws it again, magnified about `at`); `caption`, what the drag reads, on the
 *  disc's far side from the finger, kept to the disc's edge near the canvas's edge. */
export function Loupe({
  at,
  box,
  inset,
  source,
  caption,
}: {
  at: LoupeAt;
  box: Pair;
  inset: Inset;
  source: string;
  caption?: { readonly words: string; readonly role: ChipRole; readonly data?: Data } | null;
}) {
  if (at === null) return null;
  const { size, magnify } = LOUPE;
  const { cx, cy, r, captionAbove, captionAlign } = loupeDisc(at, box, inset);
  // centred on the disc, or kept to its edge near the room's edge
  const captionX = captionAlign === "end" ? cx + r : captionAlign === "start" ? cx - r : cx;
  return (
    <>
      <svg
        aria-hidden="true"
        className="pointer-events-none absolute overflow-hidden rounded-full shadow-menu"
        style={{ left: cx - r, top: cy - r, width: size, height: size }}
        viewBox={`0 0 ${String(size)} ${String(size)}`}
        data-loupe=""
      >
        <circle cx={r} cy={r} r={r} className="fill-card" />
        <g
          transform={`translate(${String(r)} ${String(r)}) scale(${String(magnify)}) translate(${String(-at[0])} ${String(-at[1])})`}
        >
          <use href={`#${source}`} />
        </g>
        {/* where the press is: a cross, cased */}
        <path
          d={`M ${String(r - 8)} ${String(r)} H ${String(r + 8)} M ${String(r)} ${String(r - 8)} V ${String(r + 8)}`}
          className="stroke-edit-rim-dark"
          strokeWidth={3}
        />
        <path
          d={`M ${String(r - 8)} ${String(r)} H ${String(r + 8)} M ${String(r)} ${String(r - 8)} V ${String(r + 8)}`}
          className="stroke-edit-rim-light"
          strokeWidth={1}
        />
        <circle cx={r} cy={r} r={r - 1} className="fill-none stroke-edit-rim-dark" strokeWidth={2} />
      </svg>
      {caption == null ? null : (
        <CanvasChip
          at={[captionX, captionAbove ? cy - r - 4 : cy + r + 4]}
          role={caption.role}
          place={CAPTION_PLACE[captionAbove ? "above" : "below"][captionAlign]}
          data={{ ...caption.data, "data-loupe-caption": "" }}
        >
          {caption.words}
        </CanvasChip>
      )}
    </>
  );
}
