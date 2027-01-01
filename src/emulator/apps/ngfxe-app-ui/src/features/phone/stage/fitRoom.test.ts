// SPDX-License-Identifier: MPL-2.0
// A phone that stands at crisp scales elsewhere, on a phone's screen (`./fitRoom.ts`'s `largestWay`): as large as the
// stage lets it be, never smaller than at a crisp scale, and with its signs whole where it is larger than that.

import { describe, expect, it } from "vitest";

import { TOAST_LANE } from "@ngfxe/ui-kit/components/sonner";

import type { Face } from "../../../core/types";
import { CLOSE, withPills, type Takes } from "../../../model/skin/edgePills";
import { MAX_SCALE } from "../../../model/skin/layout";
import { photoPresenter } from "../../../model/skin/photoPresenter";
import type { Presenter } from "../../../model/skin/presenter";
import { allClear, floatingSets, standing, standsIn } from "../../../model/skin/scene";
import type { Silhouette } from "../../../model/skin/silhouette";
import { fitsBetween } from "../../../model/skin/size";
import { barFace, photoSkin } from "../../../test/skins";
import { PHONE_BAR, SUITE } from "../../../test/windows";
import { fitRoomOf, largestWay, wayOf } from "./fitRoom";

/** Phones' windows, upright and on their sides, with their browser's bars and without, and their pixel ratios. */
const WINDOWS = [
  [375, 553, 2],
  [375, 667, 2],
  [667, 331, 2],
  [360, 640, 2],
  [414, 719, 2],
  [390, 664, 3],
  [430, 751, 3],
  [805, 368, 3],
  [412, 915, 2.625],
  [915, 412, 2.625],
] as const;

interface Shown {
  readonly p: Presenter;
  readonly face: Face;
  readonly cases?: (view: string) => Silhouette | null;
}

function shown({ p, face, cases = () => null }: Shown, [w, h, dpr]: readonly [number, number, number], bar = true) {
  const turned = w > h;
  const taken = bar ? PHONE_BAR : 0;
  const room = turned ? { width: w - taken, height: h, dpr } : { width: w, height: h - taken, dpr };
  const clear = floatingSets(room, {
    upright: !turned,
    tab: !bar,
    sizes: { tab: { w: 44, h: 24 }, lane: { one: TOAST_LANE.band, two: TOAST_LANE.two } },
  });
  const at = (takes: Takes) => ({
    room: fitRoomOf(room, {
      beside: { top: 0, right: 0, bottom: 0, left: 0 },
      drawn: p.kind === "generic",
      sideways: false,
      alone: false,
      takes,
      across: false,
      down: false,
    }),
    poses: Array.from(
      { length: Math.max(1, face.poses.length) },
      (_, pose) => (scale: number, ratio: number) =>
        withPills(p.layout({ pose, views: p.shown(pose), scale, dpr: ratio }), face, room, cases, takes),
    ),
  });
  const way = largestWay(at, clear);
  const fit = way.between ?? way.crisp;
  const crisp = wayOf({ takes: "crisp", ...at("crisp") }, clear, true);
  const scenes = way.poses.map((lay) => lay(fit.scale, fit.dpr));
  return {
    room,
    clear,
    way,
    fit,
    crisp,
    scenes,
    times: (fit.scale * dpr) / fit.dpr,
    crispTimes: (crisp.crisp.scale * dpr) / crisp.crisp.dpr,
    /** How much of the stage the phone fills, the way it fills more, in the pose that fills most. */
    fills: Math.max(
      ...scenes.map((s) => {
        const e = standing(s);
        return Math.max(e.w / room.width, e.h / room.height);
      }),
    ),
  };
}

const PHONES = SUITE.filter(({ face }) => !face.poses.some((_, p) => fitsBetween(face, p)));
const allIn = () =>
  PHONES.flatMap((q) =>
    WINDOWS.flatMap((w) =>
      [true, false].map((bar) => ({
        title: `${q.title} in ${w.join(" ")}${bar ? "" : ", no bar"}`,
        ...shown(q, w, bar),
      })),
    ),
  );

let every: ReturnType<typeof allIn> | null = null;
/** Every one of them in every window (the kit's lengths are there only once a test runs). */
const inEvery = () => (every ??= allIn());

describe("a phone at crisp scales elsewhere, on a phone's screen", () => {
  it("fills the stage one way, but for the largest scale and a phone that opens", () => {
    for (const { title, way, fills } of inEvery())
      if (way.poses.length === 1 && way.crisp.scale < MAX_SCALE) expect(fills, title).toBeGreaterThan(0.88);
  });

  it("is never smaller than at its crisp scale, and stands at that but where it is larger", () => {
    for (const { title, way, times, crispTimes } of inEvery()) {
      if (way.takes === "crisp") expect(times, title).toBe(crispTimes);
      else expect(times / crispTimes, title).toBeGreaterThan(1.02);
      if (way.takes === "crisp") expect(way.between, title).toBeNull();
    }
  });

  it("stands whole where it is larger, clear of the stage's edges and of what floats there, in every pose", () => {
    for (const { title, way, room, clear, scenes } of inEvery()) {
      if (way.takes === "crisp") continue;
      const keep = { top: CLOSE, right: CLOSE, bottom: CLOSE, left: CLOSE };
      for (const scene of scenes) {
        expect(scene.cramped, title).toBeUndefined();
        expect(standsIn(scene, { ...room, keep }), title).toEqual({ x: true, y: true });
        expect(clear.length === 0 || clear.some((c) => allClear(scene, room, c)), title).toBe(true);
      }
    }
  });

  it("takes the width of a screen that four pixels a pixel are just too wide for", () => {
    // the 6600's picture, its frame, its display and how far the phone reaches in it
    const face = { ...barFace(176, 208), skins: [photoSkin([998, 1818], [3, 7, 962, 1773], [200, 347, 571, 679])] };
    const [skin] = face.skins;
    const p = skin && photoPresenter(face, skin);
    if (!p) throw new Error("no picture");
    const rows = Array.from({ length: 100 }, (_, i) => i > 0 && i < 97);
    const cases = (): Silhouette => ({
      step: 18.18,
      left: rows.map((on) => (on ? 21 : null)),
      right: rows.map((on) => (on ? 948 : null)),
      top: Array.from({ length: 55 }, (_, i) => (i > 1 && i < 52 ? 25 : null)),
      tone: null,
    });
    for (const bar of [true, false]) {
      const { crispTimes, times, fit, scenes, room } = shown({ p, face, cases }, [412, 915, 2.625], bar);
      expect(crispTimes).toBe(3);
      expect(fit.scale).toBe(4);
      expect(times).toBeGreaterThan(3.6);
      const reach = scenes[0]?.items[0]?.reach;
      expect((reach?.w ?? 0) / room.width).toBeGreaterThan(0.96);
      expect((reach?.w ?? 0) / room.width).toBeLessThanOrEqual(1 - (2 * CLOSE - 0.5) / room.width);
    }
  });

  it("stands at crisp scales alone on a computer's", () => {
    for (const q of PHONES.slice(0, 8)) {
      const room = { width: 980, height: 720, dpr: 1 };
      const at = (scale: number, dpr: number) => q.p.layout({ pose: 0, views: q.p.shown(0), scale, dpr });
      expect(wayOf({ takes: "crisp", room, poses: [at] }, [], true).between, q.title).toBeNull();
    }
  });
});
