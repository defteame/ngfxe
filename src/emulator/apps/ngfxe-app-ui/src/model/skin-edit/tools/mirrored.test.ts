// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { ctxOf, keyAt, testDoc } from "../../../test/skinTools";
import { outlineOf, withOutline, type ShapeRef, type SkinDoc } from "../document";
import { axisUpright } from "../axis";
import { readRing } from "../ring-edit";
import { mirrorEdit, mirrorFor, moveBoth } from "./mirrored";

const pointsIn = (doc: SkinDoc, ref: ShapeRef) => {
  const o = outlineOf(doc, ref);
  return o?.kind === "ring" ? readRing(o.ring) : [];
};
const ID4 = [0, 1, 2, 3];

describe("a field typed under the mirror", () => {
  it("writes the answering point of a pair as the typed point's mirror image", () => {
    const doc = testDoc();
    const m = mirrorFor(ctxOf(doc, { mirror: true }));
    // key 1's point 1 typed to x 185
    const ring = [
      [100, 600],
      [185, 600],
      [180, 650],
      [100, 650],
    ] as const;
    const done = mirrorEdit(
      doc,
      keyAt(0),
      false,
      ring.map((p) => [p[0], p[1]] as [number, number]),
      ID4,
      m,
    );
    expect(pointsIn(done.doc, keyAt(0))[1]?.at).toEqual([185, 600]);
    expect(done.partner).toEqual(keyAt(2));
    expect(pointsIn(done.doc, keyAt(2)).map((p) => p.at)).toContainEqual([415, 600]);
    // nothing follows with mirror mode off
    const off = mirrorEdit(
      doc,
      keyAt(0),
      false,
      ring.map((p) => [p[0], p[1]] as [number, number]),
      ID4,
      null,
    );
    expect(pointsIn(off.doc, keyAt(2))).toEqual(pointsIn(doc, keyAt(2)));
  });

  it("writes a partner that does not answer as the shape's mirror image, and says so", () => {
    const base = withOutline(testDoc(), keyAt(2), {
      kind: "ring",
      ring: [
        [423, 600],
        [500, 600],
        [500, 650],
        [420, 650],
      ],
    });
    const m = mirrorFor(ctxOf(base, { mirror: true, axis: axisUpright(300, 0) }));
    const ring = pointsIn(base, keyAt(0)).map((p) => [p.at[0], p.at[1] + 1] as [number, number]);
    const done = mirrorEdit(base, keyAt(0), false, ring, ID4, m);
    expect(done.said).toBe("3 written as 1's mirror image");
    expect(pointsIn(done.doc, keyAt(2)).map((p) => p.at)).toEqual([
      [500, 601],
      [420, 601],
      [420, 651],
      [500, 651],
    ]);
  });

  it("mirrors a typed point within a shape that is its own partner", () => {
    const doc = testDoc();
    const m = mirrorFor(ctxOf(doc, { mirror: true }));
    const two = pointsIn(doc, keyAt(1));
    // key 2's point 0 (at [340, 625]) typed to x 345: its answer, point 2, to x 255
    const ring = two.map((p, i) =>
      i === 0
        ? {
            at: [345, 625] as [number, number],
            in: [0, -13.81] as [number, number],
            out: [0, 13.81] as [number, number],
            smooth: true,
          }
        : {
            at: [p.at[0], p.at[1]] as [number, number],
            in: [p.in[0], p.in[1]] as [number, number],
            out: [p.out[0], p.out[1]] as [number, number],
            smooth: true,
          },
    );
    const done = mirrorEdit(doc, keyAt(1), false, ring, ID4, m);
    expect(pointsIn(done.doc, keyAt(1))[2]?.at).toEqual([255, 625]);
  });
});

describe("shapes moved whole under the mirror", () => {
  it("moves a pair as one, and slides a shape that is its own partner along the axis", () => {
    const doc = testDoc();
    const m = mirrorFor(ctxOf(doc, { mirror: true }));
    const pair = moveBoth(doc, [keyAt(0)], [5, 2], m);
    expect(pair.partners).toEqual([keyAt(2)]);
    expect(pointsIn(pair.doc, keyAt(2))[0]?.at).toEqual([415, 602]);
    const self = moveBoth(doc, [keyAt(1)], [5, 2], m);
    expect(pointsIn(self.doc, keyAt(1))[0]?.at).toEqual([340, 627]);
    expect(self.said).toBe("2 stays on the axis; turn Mirror off to move it");
  });
});
