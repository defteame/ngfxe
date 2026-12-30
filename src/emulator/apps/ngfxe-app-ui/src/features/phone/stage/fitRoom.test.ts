// SPDX-License-Identifier: MPL-2.0
// A phone that stands at crisp sizes, on a phone's screen (`./fitRoom.ts`'s `betweenSteps`): between two of them where
// the crisp one leaves more than a quarter of the stage empty, and as it was everywhere else.

import { describe, expect, it } from "vitest";

import { TOAST_LANE } from "@ngfxe/ui-kit/components/sonner";

import { floatingSets, posesFit, standing, standsIn, type PoseAt } from "../../../model/skin/scene";
import { fitsBetween } from "../../../model/skin/size";
import { betweenClear } from "../../../shared/layout/occluders";
import { PHONE_BAR, SUITE } from "../../../test/windows";
import { betweenSteps } from "./fitRoom";

/** Phones' windows with their browser's bars, upright and on their sides, and their pixel ratios. */
const WINDOWS = [
  [375, 553, 2],
  [375, 667, 2],
  [667, 331, 2],
  [360, 640, 2],
  [414, 719, 2],
  [390, 664, 3],
  [430, 751, 3],
  [805, 368, 3],
] as const;

const PHONES = SUITE.filter(({ face }) => !face.poses.some((_, p) => fitsBetween(face, p)));

function shown({ p, face }: (typeof SUITE)[number], [w, h, dpr]: readonly [number, number, number]) {
  const turned = w > h;
  const room = turned ? { width: w - PHONE_BAR, height: h, dpr } : { width: w, height: h - PHONE_BAR, dpr };
  const clear = floatingSets(room, {
    upright: !turned,
    tab: false,
    sizes: { tab: null, lane: { one: TOAST_LANE.band, two: TOAST_LANE.two } },
  });
  const poses = Array.from(
    { length: Math.max(1, face.poses.length) },
    (_, pose): PoseAt =>
      (scale, ratio) =>
        p.layout({ pose, views: p.shown(pose), scale, dpr: ratio }),
  );
  const crisp = posesFit(room, poses, clear);
  /** How much of the stage the phone fills, the way it fills more, in the pose that fills most. */
  const fills = (fit: { scale: number; dpr: number }) =>
    Math.max(
      ...poses.map((at) => {
        const e = standing(at(fit.scale, fit.dpr));
        return Math.max(e.w / room.width, e.h / room.height);
      }),
    );
  return { room, poses, crisp, between: betweenSteps(room, poses, crisp, clear), fills };
}

describe("a phone between two crisp sizes on a phone's screen", () => {
  it.each(WINDOWS)("fills %i by %i at %i pixels where a crisp one leaves much of it empty", (...w) => {
    for (const q of PHONES) {
      const { room, poses, crisp, between, fills } = shown(q, w);
      if (between === null) continue;
      expect(fills(crisp), q.title).toBeLessThan(0.75);
      // a third larger at least, never as large as the next crisp size, every pose clear of the stage's edges
      const times = (between.scale * room.dpr) / between.dpr;
      expect(times / crisp.scale, q.title).toBeGreaterThanOrEqual(1.33);
      expect(times, q.title).toBeLessThan(crisp.scale + 1);
      const c = betweenClear(room.height);
      const keep = { top: c, right: c, bottom: c, left: c };
      for (const at of poses)
        expect(standsIn(at(between.scale, between.dpr), { ...room, keep }), q.title).toEqual({ x: true, y: true });
    }
  });

  it("stays at its crisp size where that fills three quarters of the stage", () => {
    for (const q of PHONES)
      for (const w of WINDOWS) {
        const { between, crisp, fills } = shown(q, w);
        if (fills(crisp) >= 0.75) expect(between, `${q.title} in ${w.join(" ")}`).toBeNull();
      }
  });

  it("is no longer half as large on a small screen where two pixels a pixel are just too large", () => {
    const small = PHONES.filter((q) => q.title.startsWith("npl5") || q.title.startsWith("nhl4jx"));
    const pictures = small.filter((q) => q.p.kind !== "generic");
    expect(pictures.length).toBeGreaterThan(1);
    for (const q of pictures) {
      const { room, crisp, between } = shown(q, [375, 553, 2]);
      expect([crisp.scale, between?.scale], q.title).toEqual([1, 2]);
      expect((2 * room.dpr) / (between?.dpr ?? 99), q.title).toBeGreaterThan(1.8);
    }
  });
});
