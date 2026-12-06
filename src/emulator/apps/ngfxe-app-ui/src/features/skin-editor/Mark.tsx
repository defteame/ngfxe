// SPDX-License-Identifier: MPL-2.0
// A mark over the picture: its glyph in its role's colour, solid where selected, over its two rims (`./glyphs.ts`).

import {
  type Glyph,
  MARKS,
  type MarkKind,
  EDGE,
  RIM,
  FILL,
  STROKE,
  DECOR,
  type Data,
  glyphOf,
  useMarkScale,
} from "./glyphs";

/** One element of a glyph's shape (its casing's or its own). */
function GlyphShape({
  glyph,
  at,
  size,
  k,
  toward,
  className,
  strokeWidth,
  extra,
}: {
  glyph: Exclude<Glyph, "ring">;
  at: readonly [number, number];
  size: number;
  k: number;
  toward?: readonly [number, number] | undefined;
  className: string;
  strokeWidth?: number;
  extra?: Record<string, unknown>;
}) {
  const g = glyphOf(glyph, at, size, k, toward);
  const common = {
    className,
    ...(strokeWidth === undefined ? {} : { strokeWidth, vectorEffect: "non-scaling-stroke" as const }),
    ...extra,
  };
  if (g.tag === "rect") return <rect {...g.attrs} {...common} />;
  if (g.tag === "circle") return <circle {...g.attrs} {...common} />;
  return <path {...g.attrs} {...common} />;
}

/** A mark of `kind` (`MARKS`') at `at`: solid where `on` (selected), else hollow; cased in its two rims.
 *  Its own element carries `data` (and its kind, `data-mark`). */
export function Mark({
  kind,
  at,
  k,
  on,
  toward,
  data,
}: {
  kind: MarkKind;
  at: readonly [number, number];
  k: number;
  on: boolean;
  /** A rounded corner's way to the corner it rounds (its glyph's rounded corner faces it). */
  toward?: readonly [number, number];
  data?: Data;
}) {
  const { role, glyph } = MARKS[kind];
  const size = MARKS[kind].size * useMarkScale();
  const outline = glyph === "ring" ? "circle" : glyph;
  // the glyph's edge lies half outside its size: the rims start where it ends
  const outer = size + EDGE;
  return (
    <>
      <GlyphShape
        glyph={outline}
        at={at}
        size={outer + 4 * RIM}
        k={k}
        toward={toward}
        className="fill-edit-rim-light"
        extra={DECOR}
      />
      <GlyphShape
        glyph={outline}
        at={at}
        size={outer + 2 * RIM}
        k={k}
        toward={toward}
        className="fill-edit-rim-dark"
        extra={DECOR}
      />
      <GlyphShape
        glyph={outline}
        at={at}
        size={size}
        k={k}
        toward={toward}
        className={`${on ? FILL[role] : "fill-edit-rim-light"} ${STROKE[role]}`}
        strokeWidth={EDGE}
        extra={{ ...data, "data-mark": kind, "data-role": role }}
      />
      {/* a ring's dot at its middle, a third of it */}
      {glyph === "ring" ? <circle cx={at[0]} cy={at[1]} r={(size / 6) * k} className={FILL[role]} {...DECOR} /> : null}
    </>
  );
}
