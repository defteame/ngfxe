// SPDX-License-Identifier: MPL-2.0
// What the phone's bar holds (`./line.ts`): one gap between any two neighbours, on every edge a phone has, and no other
// as something comes or goes; where it would be too small, the speed's gauge goes first, then what the menu's Status says
// too, and never a control or what is live.

import { describe, expect, it } from "vitest";

import { LEAST, lineShape, MOST, RAIL_END, START, type LineForm, type LineHas } from "./line";

/** The bar on an edge so long, without a safe area. */
const on = (form: LineForm, edge: number, has: LineHas = {}) =>
  lineShape(form, edge - START[form] - (form === "rail" ? RAIL_END : 0), has);
/** What the bar holds, in its order. */
const held = (form: LineForm, edge: number, has: LineHas = {}) => {
  const s = on(form, edge, has);
  return [
    ...(s.network ? ["network"] : []),
    ...(has.placed === true ? ["signs"] : []),
    ...(has.unsaved === true ? [s.unsaved ? "Not saved" : "unsaved"] : []),
    ...(s.speed && has.failed !== true ? [s.gauge ? "gauge" : "speed"] : []),
    ...(has.lid === true ? [s.whole ? "Open lid" : "lid"] : []),
  ].join(", ");
};

const LID = { lid: true } as const;
const TOLD = { lid: true, told: true } as const;
const DIAG = { diag: true } as const;

describe("the phone's bar as a row", () => {
  it("holds its four items at every width of a phone, one gap apart, and what is more is free", () => {
    for (const w of [320, 343, 360, 390, 430, 600]) expect(held("row", w)).toBe("network, gauge");
    const gaps = [320, 343, 360, 390, 430, 600].map((w) => on("row", w).gap);
    expect(gaps[0]).toBeGreaterThan(20);
    expect(gaps.slice(2)).toEqual([MOST.row, MOST.row, MOST.row, MOST.row]);
  });

  it("has the lid beside them, and at the narrowest the mark in the place of the speed's gauge", () => {
    for (const w of [320, 343, 360, 393]) expect(held("row", w, LID)).toBe("network, gauge, lid");
    expect(held("row", 320, { ...LID, ...DIAG })).toBe("network, speed, lid");
    expect(held("row", 343, { ...LID, ...DIAG })).toBe("network, gauge, lid");
  });

  it("says in full what a lid nobody has used does, where nothing goes for it", () => {
    expect(held("row", 320, TOLD)).toBe("network, gauge, lid");
    expect(held("row", 343, TOLD)).toBe("network, gauge, lid");
    expect(held("row", 360, TOLD)).toBe("network, gauge, Open lid");
  });

  it("stands as it stood once the lid is used: the same gap, and the same items beside it", () => {
    for (const more of [{}, DIAG, { placed: true }, { unsaved: true }, { failed: true }])
      for (let w = 320; w <= 640; w += 1) {
        const [told, used] = [TOLD, LID].map((lid) => on("row", w, { ...lid, ...more }));
        expect({ ...told, whole: false }, `${String(w)} ${JSON.stringify(more)}`).toEqual(used);
      }
  });

  it("has what is live or wrong before the speed, or in the network's place", () => {
    expect(held("row", 393, { placed: true })).toBe("network, signs, gauge");
    expect(held("row", 360, { placed: true })).toBe("signs, gauge");
    expect(held("row", 320, { ...LID, placed: true })).toBe("signs, gauge, lid");
    // a phone that failed has no speed
    expect(held("row", 320, { ...LID, failed: true, placed: true })).toBe("network, signs, lid");
  });

  it("says *Not saved* in words where there is the room beside all the rest, else by its sign", () => {
    expect(held("row", 430, { unsaved: true })).toBe("network, Not saved, gauge");
    expect(held("row", 393, { unsaved: true })).toBe("network, unsaved, gauge");
    expect(held("row", 360, { unsaved: true })).toBe("unsaved, gauge");
    expect(held("row", 393, { unsaved: true, placed: true })).toBe("signs, unsaved, gauge");
  });
});

describe("the phone's bar as a rail", () => {
  it("holds what the row holds where a page on its side is as high as a phone is wide", () => {
    for (const h of [331, 337, 343, 366, 368, 393]) {
      expect(held("rail", h), String(h)).toBe("network, gauge");
      expect(held("rail", h, LID), String(h)).toBe("network, gauge, lid");
      expect(held("rail", h, { ...LID, ...DIAG }), String(h)).toBe("network, gauge, lid");
    }
  });

  it("gives up in one order on a lower one: the gauge, the speed, the network's bars", () => {
    const seen: string[] = [];
    for (let h = 330; h >= 180; h -= 1) {
      const now = held("rail", h, { ...LID, ...DIAG });
      if (now !== seen.at(-1)) seen.push(now);
    }
    expect(seen).toEqual(["network, gauge, lid", "network, speed, lid", "network, lid", "lid"]);
    // the lowest page on its side a phone has: 320 by 568 with the browser's bars over it
    expect(held("rail", 276, LID)).toBe("network, gauge, lid");
    expect(held("rail", 276, { ...LID, ...DIAG })).toBe("network, gauge, lid");
  });

  it("has no room across for the longer words, however long it is", () => {
    for (const edge of [331, 368, 413, 900])
      expect(on("rail", edge, { ...TOLD, unsaved: true })).toMatchObject({ whole: false, unsaved: false });
  });
});

describe("the phone's bar", () => {
  const cases: LineHas[] = [{}, LID, TOLD, { failed: true }, { ...LID, failed: true }];
  /** Every bar from 320 px up, by what is always there in it. */
  const each = (see: (form: LineForm, edge: number, has: LineHas) => void) => {
    for (const form of ["row", "rail"] as const)
      for (const has of cases)
        for (const diag of [false, true])
          for (let edge = 320; edge <= 640; edge += 4) see(form, edge, { ...has, diag });
  };

  it("has one gap whatever comes or goes, from the least one to the most", () => {
    each((form, edge, has) => {
      const { gap } = on(form, edge, has);
      expect(gap).toBeGreaterThanOrEqual(LEAST[form]);
      expect(gap).toBeLessThanOrEqual(MOST[form]);
      for (const more of [{ placed: true }, { unsaved: true }, { placed: true, unsaved: true }]) {
        const now = `${form} ${String(edge)} ${JSON.stringify({ ...has, ...more })}`;
        expect(on(form, edge, { ...has, ...more }).gap, now).toBeCloseTo(gap, 1);
      }
    });
  });

  it("never leaves out the speed for one thing that is live or wrong, and no control for any", () => {
    each((form, edge, has) => {
      if (has.failed !== true) expect(on(form, edge, { ...has, placed: true }).speed).toBe(on(form, edge, has).speed);
      expect(on(form, edge, { ...has, placed: true, unsaved: true }).whole).toBe(on(form, edge, has).whole);
    });
  });
});
