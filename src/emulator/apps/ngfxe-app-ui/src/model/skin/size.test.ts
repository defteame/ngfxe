// SPDX-License-Identifier: MPL-2.0
import { SKIN_FACES } from "@ngfxe/core/skin-cases";
import { describe, expect, it } from "vitest";

import { MAX_SCALE } from "./layout";
import {
  chosen,
  exactTimes,
  fitsBetween,
  fitTimes,
  isLeast,
  isMost,
  keptSize,
  keptText,
  nextScale,
  optionsSize,
  realNear,
  realStep,
  realWithin,
  sameMeasure,
  mostOf,
  sameSize,
  shownBetween,
  shownScale,
  shownTimes,
  sizedByPose,
  sizeKey,
  sizeOf,
  sizeText,
  sizeWords,
  stepped,
  type Size,
} from "./size";

describe("the phone's size", () => {
  it("shows as large as fits at the fit, a ceiling at most at the fit, a scale above it as chosen", () => {
    expect(shownScale("fit", { fit: 4, real: null })).toBe(4);
    // chosen at or below the fit: a ceiling
    expect(chosen(3, 4)).toEqual({ n: 3, above: false });
    expect(chosen(4, 4)).toEqual({ n: 4, above: false });
    expect(shownScale(chosen(3, 4), { fit: 4, real: null })).toBe(3);
    expect(shownScale(chosen(3, 4), { fit: 2, real: null })).toBe(2);
    expect(shownScale(chosen(3, 4), { fit: 6, real: null })).toBe(3);
    // chosen above it: kept, the stage scrolls
    expect(chosen(6, 4)).toEqual({ n: 6, above: true });
    expect(shownScale(chosen(6, 4), { fit: 2, real: null })).toBe(6);
    // kept to the scales there are
    expect(chosen(0, 4)).toEqual({ n: 1, above: false });
    expect(chosen(MAX_SCALE + 3, 4)).toEqual({ n: MAX_SCALE, above: true });
  });

  it("shows no size larger than is offered: the nearest there is, the one chosen kept for a larger glass", () => {
    const m = { fit: 2, most: 4, real: realStep(6, true) };
    expect([mostOf(m), mostOf(null), mostOf({ fit: 2 })]).toEqual([4, MAX_SCALE, MAX_SCALE]);
    const seven = chosen(7, m.fit);
    expect([seven, shownScale(seven, m), shownScale(chosen(3, m.fit), m)]).toEqual([{ n: 7, above: true }, 4, 3]);
    expect([shownScale("real", m), shownScale("fit", m)]).toEqual([4, 2]);
    // never below what Fit is drawn at
    expect(mostOf({ fit: 4, most: 4, between: { n: 5, times: 4.6 } })).toBe(5);
    expect(sameMeasure({ ...m, tall: true }, { ...m, most: 5, tall: true })).toBe(false);
  });

  it("shows the real size at its crisp step, or as large as fits where the skin has no measured size", () => {
    const r = realStep(2.6, true);
    expect(r).toEqual({ n: 3, exact: 2.6, sure: true });
    expect(shownScale("real", { fit: 5, real: r })).toBe(3);
    expect(shownScale("real", { fit: 5, real: null })).toBe(5);
    // smaller than a step: the least scale there is
    expect(realStep(0.3, true).n).toBe(1);
    expect(realStep(40, true).n).toBe(MAX_SCALE);
  });

  it("is called real within 3 % on a measured screen, else about it", () => {
    expect(realNear(realStep(3.05, true))).toBe(true);
    expect(realNear(realStep(2.85, true))).toBe(false);
    expect(realNear(realStep(3, false))).toBe(false);
    expect(sizeWords("real", 3, realStep(3.05, true))).toBe("Real");
    expect(sizeWords("real", 3, realStep(2.6, true))).toBe("≈ Real");
    expect(sizeWords("real", 3, realStep(3, false))).toBe("≈ Real");
    expect(sizeWords("real", 4, null)).toBe("Fit");
    expect(sizeWords("fit", 4, null)).toBe("Fit");
    // a scale: the one shown (a ceiling the room took down says so)
    expect(sizeWords(chosen(5, 6), 3, null)).toBe("3×");
  });

  it("shows a fit between two scales at the one drawn, named by what it comes to, a step larger the whole scale", () => {
    const m = { fit: 1, between: { n: 2, times: 1.7 }, real: null };
    expect(fitTimes(m)).toBe(1.7);
    expect(fitTimes({ fit: 1 })).toBe(1);
    expect(shownScale("fit", m)).toBe(2);
    expect([shownTimes("fit", 2, m), sizeWords("fit", 1.7, null)]).toEqual([1.7, "Fit"]);
    // chosen, the scale above it is itself and the stage scrolls; the one below it is crisp
    const two = chosen(2, m.fit);
    expect(two).toEqual({ n: 2, above: true });
    expect([shownScale(two, m), shownTimes(two, 2, m)]).toEqual([2, 2]);
    expect([shownScale(chosen(1, m.fit), m), shownTimes(chosen(1, m.fit), 1, m)]).toEqual([1, 1]);
    // a ceiling of a larger room comes down to it, and says so
    const five = chosen(5, 6);
    expect([shownScale(five, m), shownTimes(five, 2, m)]).toEqual([2, 1.7]);
    // no measured size: as the fit; a measured one at its own step
    expect(shownBetween("real", 2, m)).toBe(true);
    expect(shownBetween("real", 2, { ...m, real: realStep(2, true) })).toBe(false);
    // the steps from it, and from the whole scale
    expect([stepped("fit", 2, m, 1), stepped("fit", 2, m, -1)]).toEqual([2, 1]);
    expect([stepped(two, 2, m, 1), stepped(two, 2, m, -1)]).toEqual([3, "fit"]);
    expect([stepped("fit", 3, null, 1), stepped("fit", 1, null, -1)]).toEqual([4, 1]);
  });

  it("shows a fit below the least scale under every ceiling, with no size smaller than it", () => {
    const m = { fit: 1, between: { n: 2, times: 0.9 }, real: null };
    for (const size of ["fit", chosen(1, m.fit), chosen(3, 4)] as const) {
      expect([shownScale(size, m), shownTimes(size, 2, m), isLeast(size, 2, m)]).toEqual([2, 0.9, true]);
    }
    const two = chosen(2, m.fit);
    expect([shownScale(two, m), shownTimes(two, 2, m), isLeast(two, 2, m)]).toEqual([2, 2, false]);
    expect(stepped("fit", 2, m, 1)).toBe(2);
    // between two scales the crisp one is smaller, and the least is the least with no measure too
    expect(isLeast("fit", 2, { between: { n: 2, times: 1.7 }, real: null })).toBe(false);
    expect([isLeast("fit", 1, null), isLeast("fit", 2, null)]).toEqual([true, false]);
  });

  it("stands between two crisp scales on a phone held sideways and on a communicator alone", () => {
    const pose = { id: "a", title: "A", sensed: false, hold: "upright" as const, displays: [0], keys: [], next: [] };
    const two = [{ ...pose, hold: "right" as const }, pose];
    expect([0, 1].map((p) => fitsBetween({ form: "communicator", poses: two }, p))).toEqual([true, true]);
    expect(fitsBetween({ form: "bar", poses: two.slice(0, 1) }, 0)).toBe(true);
    // a fold keeps one size as it opens
    expect([0, 1].map((p) => fitsBetween({ form: "fold", poses: [pose, pose] }, p))).toEqual([false, false]);
  });

  it("is a crisp scale on every shipped phone held upright, and on one that opens as large as it was", () => {
    const upright = SKIN_FACES.filter(({ face }) => face.poses.every((p) => p.hold === "upright"));
    expect(upright.length).toBeGreaterThan(10);
    for (const { name, face } of upright.filter((f) => !sizedByPose(f.face)))
      expect(
        [0, 1].map((p) => fitsBetween(face, p)),
        name,
      ).toEqual([false, false]);
  });

  it("is never shown larger than as large as fits where it would stand in the stage", () => {
    const r = realStep(4.02, false);
    // larger than the fit only because a key would stand under a control: kept to the fit
    expect(realWithin(r, 3, () => true)).toEqual({ ...r, n: 3 });
    // larger than the stage: as it is (the stage scrolls)
    expect(realWithin(r, 3, () => false)).toBe(r);
    // at or below the fit: as it is
    expect(realWithin(r, 4, () => true)).toBe(r);
    expect(realWithin(null, 3, () => true)).toBeNull();
  });

  it("takes a smaller scale at once, a larger one only where it may grow", () => {
    expect(nextScale(4, 3, false)).toBe(3);
    expect(nextScale(4, 5, false)).toBe(4);
    expect(nextScale(4, 5, true)).toBe(5);
    expect(nextScale(4, 4, false)).toBe(4);
  });

  it("is kept as text per phone and orientation, and read back", () => {
    expect(sizeKey("ab12", true)).toBe("ngfxe.size.ab12.tall");
    expect(sizeKey("ab12", false)).toBe("ngfxe.size.ab12.wide");
    for (const size of ["fit", "real", { n: 3, above: false }, { n: 6, above: true }] as const) {
      expect(sizeOf(sizeText(size))).toEqual(size);
    }
    expect(sizeText({ n: 6, above: true })).toBe("6+");
    for (const bad of [null, "", "0", "9", "fits", "3++", "-1", "12"]) expect(sizeOf(bad), String(bad)).toBeNull();
  });

  it("is kept per pose where each has its own, the others' as they were", () => {
    const three = { n: 3, above: true };
    const open = keptText(null, three, "open");
    expect(open).toBe("open=3+");
    const both = keptText(open, "fit", "closed");
    expect([keptSize(both, "open"), keptSize(both, "closed")]).toEqual([three, "fit"]);
    expect(keptSize(keptText(both, "real", "open"), "open")).toBe("real");
    expect(keptSize(keptText(both, "real", "open"), "closed")).toBe("fit");
    // none kept, forgotten, or one of a phone of one size: none
    for (const text of [null, "", "fit"]) expect(keptSize(text, "open"), String(text)).toBeNull();
    // the whole phone's one size, and beside it that of its display alone
    expect([keptText("4", three), keptSize("3+")]).toEqual(["3+", three]);
    const alone = keptText("fit", three, "close-up-drawn");
    expect([keptSize(alone), keptSize(alone, "close-up-drawn"), keptSize(open)]).toEqual(["fit", three, null]);
    const again = keptText(alone, { n: 2, above: false });
    expect([keptSize(again), keptSize(again, "close-up-drawn")]).toEqual([{ n: 2, above: false }, three]);
  });

  it("of the display alone goes down to half of Fit, and is not the options'", () => {
    const m = { fit: 5, between: { n: 6, times: 5.4 }, most: 8, least: 3, real: null };
    const sizes = (dir: 1 | -1) => {
      const all: number[] = [];
      let size: Size = "fit";
      for (let at = shownScale(size, m); ; at = shownScale(size, m)) {
        all.push(shownTimes(size, at, m));
        if (dir < 0 ? isLeast(size, at, m) : isMost(size, at, m)) return all;
        const next = stepped(size, at, m, dir);
        size = next === "fit" ? next : chosen(next, m.fit);
      }
    };
    expect([sizes(-1), sizes(1)]).toEqual([
      [5.4, 5, 4, 3],
      [5.4, 6, 7, 8],
    ]);
    // one kept from a smaller room
    expect(shownScale(chosen(1, m.fit), m)).toBe(3);
    expect([optionsSize(2, m), optionsSize(0, m)]).toEqual(["fit", "fit"]);
    expect(sameMeasure({ ...m, tall: true }, { ...m, least: 2, tall: true })).toBe(false);
  });

  it("steps from a fit between two scales to the next one either way that looks another", () => {
    const at = (n: number, times: number) => ({ fit: Math.floor(times), between: { n, times }, real: null });
    expect([stepped("fit", 4, at(4, 3.2), 1), stepped("fit", 4, at(4, 3.2), -1)]).toEqual([4, 3]);
    // as good as 3x
    expect(stepped("fit", 4, at(4, 3), -1)).toBe(2);
    expect(stepped("fit", 1, at(1, 0.9), -1)).toBe(1);
  });

  it("stops at a fit between two scales on the way past it, as on either side of it", () => {
    const m = { fit: 3, between: { n: 4, times: 3.7 }, real: null };
    const walk = (from: Size, dir: 1 | -1, steps: number) => {
      const seen: (string | number)[] = [];
      let size = from;
      for (let i = 0; i < steps; i++) {
        const next = stepped(size, shownScale(size, m), m, dir);
        size = next === "fit" ? next : chosen(next, m.fit);
        seen.push(next);
      }
      return seen;
    };
    expect(walk(chosen(2, 3), 1, 4)).toEqual([3, "fit", 4, 5]);
    expect(walk(chosen(5, 3), -1, 4)).toEqual([4, "fit", 3, 2]);
    // the real size past it stops there too; a crisp fit is one of the scales
    const real = { ...m, real: realStep(4, true) };
    expect(stepped("real", 4, real, -1)).toBe("fit");
    expect([
      stepped(chosen(5, 4), 5, { fit: 4, real: null }, -1),
      stepped(chosen(3, 4), 3, { fit: 4, real: null }, 1),
    ]).toEqual([4, 4]);
  });

  it("has a larger size than a fit drawn at the largest scale and shown smaller: that scale whole", () => {
    const m = { fit: 7, between: { n: 8, times: 7.1 }, real: null };
    expect([isMost("fit", 8, m), stepped("fit", 8, m, 1)]).toEqual([false, 8]);
    expect(isMost(chosen(8, 7), 8, m)).toBe(true);
    expect([isMost("fit", 8, { fit: 8, real: null }), isMost("fit", 1, null)]).toEqual([true, false]);
    expect(isMost("fit", 5, { fit: 5, most: 5, real: null })).toBe(true);
  });

  it("has the times two fingers go from and to as they are, not to a tenth", () => {
    const m = { fit: 3, between: { n: 4, times: 3, exact: 3.094 }, real: null };
    expect(exactTimes("fit", 4, m)).toEqual({ from: 3.094, fit: 3.094 });
    expect(exactTimes(chosen(5, 3), 5, m)).toEqual({ from: 5, fit: 3.094 });
    expect(exactTimes("fit", 4, { fit: 4, real: null })).toEqual({ from: 4, fit: 4 });
    expect(exactTimes("fit", 2, null)).toEqual({ from: 2, fit: 2 });
    expect(sameMeasure({ ...m, tall: true }, { ...m, between: { ...m.between, exact: 3.05 }, tall: true })).toBe(false);
  });

  it("follows the options where none is kept, and compares", () => {
    expect(optionsSize(0, { fit: 4 })).toBe("fit");
    expect(optionsSize(2, { fit: 4 })).toEqual({ n: 2, above: false });
    expect(optionsSize(6, { fit: 4 })).toEqual({ n: 6, above: true });
    expect(sameSize("fit", "fit")).toBe(true);
    expect(sameSize("fit", { n: 1, above: false })).toBe(false);
    expect(sameSize({ n: 2, above: false }, { n: 2, above: true })).toBe(false);
    const m = { fit: 4, real: realStep(3, true), tall: true };
    expect(sameMeasure(m, { ...m, real: realStep(3, true) })).toBe(true);
    expect(sameMeasure(m, { ...m, real: null })).toBe(false);
    expect(sameMeasure(m, { ...m, tall: false })).toBe(false);
    expect(sameMeasure(m, { ...m, pose: "open" })).toBe(false);
    const between = { n: 2, times: 1.7 };
    expect(sameMeasure(m, { ...m, between })).toBe(false);
    expect(sameMeasure({ ...m, between }, { ...m, between: { ...between } })).toBe(true);
    expect(sameMeasure({ ...m, between }, { ...m, between: { n: 2, times: 1.8 } })).toBe(false);
  });
});
