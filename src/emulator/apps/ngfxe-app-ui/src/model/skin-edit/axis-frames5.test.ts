// SPDX-License-Identifier: MPL-2.0
// The editor's frame finder (`./axis.ts`'s `viewFrameOf`) held to the crate's (`ngfxe_skin::fit::symmetry` over rings)
// by the contract's `frames5` cases (`@ngfxe/core/skin-cases.json`): every built-in picture view with keys, the parts
// its frame is found from (a pinned key left out, a pinned cap counted) with their middles (area centroids of the chord
// rings), the frame, its words and its points mirrored. From the case's middles the frame is the crate's to 1e-6 px;
// from the page's own middles, whose last places the case rounds, its mirror is within 0.01 px.
import cases from "@ngfxe/core/skin-cases.json" with { type: "json" };
import type { Skin5Cap, Skin5Key, Skin5View } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import {
  axisMirror,
  frameOf,
  frameWords,
  KEYSTONE_MAX,
  middleOfPart,
  partsOfView,
  SIDE,
  viewFrameOf,
  type Pt,
  type ViewPart,
} from "./axis";
import { CENTRE, PAIRS } from "./pairs";

/** A frame as a case writes it. */
interface CaseFrame {
  readonly at: Pt;
  readonly dir: Pt;
  readonly keystone: number;
  readonly skew: number;
  readonly plane: boolean;
  readonly pairs: number;
  readonly centres: number;
  readonly misfit: number;
}

/** A view's case. */
interface Frame5Case {
  readonly look: string;
  readonly view: string;
  readonly keys: readonly Skin5Key[];
  readonly caps: readonly Skin5Cap[];
  readonly pairs: readonly { readonly parts: readonly [ViewPart, ViewPart]; readonly middles: readonly [Pt, Pt] }[];
  readonly centres: readonly { readonly part: ViewPart; readonly middle: Pt }[];
  readonly frame: CaseFrame | null;
  readonly words?: string;
  readonly points?: readonly { readonly at: Pt; readonly mirror: Pt }[];
}

interface Frames5 {
  readonly pairs: readonly (readonly [string, string])[];
  readonly centre: readonly string[];
  readonly side: readonly string[];
  readonly keystone_max: number;
  readonly views: readonly Frame5Case[];
}

const frames5 = (cases as unknown as { frames5: Frames5 }).frames5;

/** A view of the case's keys and caps, the rest of a view as any. */
const viewOf = (c: Frame5Case): Skin5View => ({
  side: "front",
  frame: [0, 0, 1, 1],
  picture: { file: "front.webp", credit: "the cases'" },
  keys: [...c.keys],
  caps: [...c.caps],
});

const apart = (a: Pt, b: Pt) => Math.hypot(a[0] - b[0], a[1] - b[1]);

describe("the frame of a /5 view, held to the crate's", () => {
  it("the cases' names and limits are the page's", () => {
    expect(frames5.pairs).toEqual(PAIRS);
    expect(frames5.centre).toEqual(CENTRE);
    expect(frames5.side).toEqual(SIDE);
    expect(frames5.keystone_max).toBe(KEYSTONE_MAX);
    expect(frames5.views.length).toBeGreaterThanOrEqual(15);
  });

  it("takes the crate's parts, their middles within 1e-6 px", () => {
    for (const c of frames5.views) {
      const at = `${c.look} ${c.view}`;
      const view = viewOf(c);
      const parts = partsOfView(view);
      expect(parts.pairs, at).toEqual(c.pairs.map((p) => p.parts));
      expect(parts.centres, at).toEqual(c.centres.map((p) => p.part));
      for (const p of c.pairs)
        p.parts.forEach((part, i) => {
          const m = middleOfPart(view, part);
          expect(m === undefined ? Infinity : apart(m, p.middles[i] ?? [0, 0]), at).toBeLessThanOrEqual(1e-6);
        });
      for (const p of c.centres) {
        const m = middleOfPart(view, p.part);
        expect(m === undefined ? Infinity : apart(m, p.middle), at).toBeLessThanOrEqual(1e-6);
      }
    }
  });

  it("finds the crate's frame from its middles to 1e-6 px, and from the page's own middles to 0.01 px", () => {
    let planes = 0;
    for (const c of frames5.views) {
      const at = `${c.look} ${c.view}`;
      // from the case's middles: the crate's frame and words
      const f = frameOf(
        c.pairs.map((p) => p.middles),
        c.centres.map((p) => p.middle),
      );
      // the page's own: its parts and middles from the view's keys and caps
      const own = viewFrameOf(viewOf(c));
      if (c.frame === null) {
        expect(f, at).toBeUndefined();
        expect(own, at).toBeUndefined();
        continue;
      }
      expect(f, at).toBeDefined();
      expect(own, at).toBeDefined();
      if (f === undefined || own === undefined) continue;
      if (f.plane) planes += 1;
      expect(apart(f.axis.at, c.frame.at), at).toBeLessThanOrEqual(1e-6);
      // a skew 1e-9 off moves a point a thousand pixels across by 1e-6 px
      expect(Math.abs(f.axis.skew - c.frame.skew), at).toBeLessThanOrEqual(1e-9);
      expect(Math.abs(f.misfit - c.frame.misfit), at).toBeLessThanOrEqual(1e-6);
      expect([f.plane, f.pairs, f.centres], at).toEqual([c.frame.plane, c.frame.pairs, c.frame.centres]);
      expect(frameWords(f), at).toBe(c.words);
      for (const p of c.points ?? []) {
        expect(apart(axisMirror(f.axis, p.at), p.mirror), at).toBeLessThanOrEqual(1e-6);
        expect(apart(axisMirror(own.axis, p.at), p.mirror), at).toBeLessThanOrEqual(0.01);
      }
      expect([own.plane, own.pairs, own.centres], at).toEqual([c.frame.plane, c.frame.pairs, c.frame.centres]);
    }
    expect(planes).toBeGreaterThanOrEqual(1);
  });
});
