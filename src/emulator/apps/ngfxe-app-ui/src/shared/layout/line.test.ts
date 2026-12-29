// SPDX-License-Identifier: MPL-2.0
// How long each item of the phone's bar is (`./line.ts`): from 320 px up everything is there, whatever the phone; a
// short edge takes the same share from every item, then the gauge; only what is live or wrong pushes anything out.

import { describe, expect, it } from "vitest";

import { lineShape, lineStyle, RAIL_END, type LineForm, type LineHas } from "./line";

/** What the bar holds and how long it is, in its order: the speed with its gauge (`gauge`) or alone (`speed`), the lid
 *  whole in words (`told`) or in one (`lid`). */
const held = (form: LineForm, room: number, has: LineHas = {}) => {
  const s = lineShape(form, room, has);
  const { speed, number, network, sound, lamp, unsaved, mark, move, told, view, app } = s.long;
  const all = { gauge: speed, speed: number, network, sound, lamp, unsaved, mark, lid: move, told, view, app };
  return Object.entries(all)
    .filter(([, px]) => px !== undefined)
    .map(([k, px]) => `${k} ${String(px)}`)
    .join(", ");
};

/** How much of the edge the bar takes. */
const sum = (form: LineForm, room: number, has: LineHas = {}) => {
  const { long } = lineShape(form, room, has);
  const px = (n: number | undefined) => n ?? 0;
  const status =
    Number(long.speed !== undefined || long.number !== undefined) +
    Number(long.network !== undefined) +
    Number(long.sound !== undefined) +
    (has.lamps ?? 0) +
    Number(long.unsaved !== undefined || long.mark !== undefined);
  const controls = has.lid === true ? 3 : 2;
  const once = Object.entries(long).filter(([k]) => k !== "gap" && k !== "lamp");
  return (
    once.reduce((n, [, l]) => n + l, 0) +
    px(long.lamp) * (has.lamps ?? 0) +
    px(long.gap) * (Math.max(0, status - 1) + controls - 1)
  );
};

const LID = { lid: true } as const;
const TOLD = { lid: true, told: true } as const;
const FIVE = "gauge 72, network 44, sound 44, view 64, app 60";

describe("the phone's bar as a row", () => {
  it("holds the same five items at every width of a phone, each with all its room from 349 px", () => {
    expect(held("row", 320)).toBe("gauge 72, network 36, sound 36, view 59, app 56");
    expect(held("row", 343)).toBe("gauge 72, network 42, sound 42, view 63, app 59");
    for (const w of [349, 360, 390, 430]) expect(held("row", w)).toBe(FIVE);
  });

  it("has the lid beside them, and the speed's gauge goes where all the least lengths don't fit with it", () => {
    expect(held("row", 320, LID)).toBe("speed 44, network 32, sound 32, lid 47, view 57, app 54");
    expect(held("row", 343, LID)).toBe("speed 44, network 36, sound 36, lid 50, view 59, app 56");
    expect(held("row", 360, LID)).toBe("gauge 72, network 34, sound 34, lid 48, view 58, app 55");
    expect(held("row", 393, LID)).toBe("gauge 72, network 41, sound 41, lid 53, view 62, app 58");
  });

  it("says in full what a lid nobody has used does, where that takes no more than the gauge", () => {
    expect(held("row", 350, TOLD)).toContain("lid ");
    expect(held("row", 351, TOLD)).toContain("told 79");
    expect(held("row", 360, TOLD)).toBe("speed 44, network 33, sound 33, told 80, view 58, app 54");
    expect(held("row", 393, TOLD)).toBe("gauge 72, network 34, sound 34, told 81, view 58, app 55");
    expect([lineShape("row", 350, TOLD).whole, lineShape("row", 351, TOLD).whole]).toEqual([false, true]);
  });

  it("has the machine's time, then the cell's name, only where every item has all its room", () => {
    const more = (w: number) => {
      const { clock, cell } = lineShape("row", w);
      return [clock, cell];
    };
    expect([451, 452, 551, 552].map(more)).toEqual([
      [false, false],
      [true, false],
      [true, false],
      [true, true],
    ]);
    expect(held("row", 552)).toBe("gauge 72, network 144, sound 44, view 64, app 60");
  });

  it("gives what is live or wrong the room of the network's bars, then of the sound and of the speed", () => {
    expect(held("row", 390, { lamps: 2 })).toBe("gauge 72, network 36, sound 36, lamp 36, view 59, app 56");
    expect(held("row", 320, { ...LID, lamps: 1 })).toBe("speed 44, sound 32, lamp 32, lid 47, view 57, app 54");
    expect(held("row", 320, { ...LID, lamps: 2 })).toBe("speed 44, lamp 32, lid 47, view 57, app 54");
    // a phone that failed has no speed, so more room for the rest
    expect(held("row", 320, { ...LID, failed: true, lamps: 1 })).toBe(
      "network 34, sound 34, lamp 34, lid 48, view 58, app 55",
    );
  });

  it("says *Not saved* in words where they fit beside all the rest, else by its sign", () => {
    expect(held("row", 390, { unsaved: true })).toBe("gauge 72, network 36, sound 36, unsaved 72, view 59, app 56");
    expect(held("row", 360, { unsaved: true })).toContain("speed 44, network 35, sound 35, unsaved 72");
    expect(held("row", 360, { ...LID, unsaved: true })).toContain("speed 44, network 33, sound 33, mark 33");
    expect(held("row", 320, { ...LID, unsaved: true })).toBe("speed 44, sound 32, mark 32, lid 47, view 57, app 54");
    expect(lineStyle(lineShape("row", 320, { ...LID, unsaved: true }))).toMatchObject({ "--line-unsaved": "32px" });
  });

  it("never leaves out a sound the browser holds back: the speed goes before it", () => {
    for (const lamps of [0, 1, 2])
      for (const lid of [false, true])
        for (let w = 320; w <= 600; w += 1)
          expect(lineShape("row", w, { held: true, lamps, lid }).long.sound, String(w)).toBeGreaterThanOrEqual(32);
    expect(held("row", 320, { ...LID, held: true, lamps: 2 })).toBe("sound 34, lamp 34, lid 48, view 58, app 55");
  });
});

describe("the phone's bar as a rail", () => {
  it("holds what the row holds, each item sign over word", () => {
    expect(held("rail", 343 - 2 * RAIL_END)).toBe("gauge 58, network 40, sound 40, view 58, app 58");
    expect(held("rail", 343 - 2 * RAIL_END, LID)).toBe("gauge 48, network 34, sound 34, lid 48, view 48, app 48");
    expect(held("rail", 343 - 21)).toBe("gauge 60, network 41, sound 41, view 60, app 60");
    expect(held("rail", 343 - 21, LID)).toBe("gauge 49, network 35, sound 35, lid 49, view 49, app 49");
    expect(held("rail", 393 - 21)).toBe("gauge 64, network 44, sound 44, view 64, app 64");
    expect(held("rail", 393 - 21, LID)).toBe("gauge 58, network 40, sound 40, lid 58, view 58, app 58");
  });

  it("has room for one sign of what is live or wrong beside all the rest, on a phone with a lid too", () => {
    for (const has of [{ lamps: 1 }, { unsaved: true }]) {
      const s = lineShape("rail", 343 - 21, { ...LID, ...has });
      expect([s.speed, s.network, s.sound]).toEqual([true, true, true]);
    }
  });

  it("has no room across for the longer words, the time and the name, however long it is", () => {
    for (const room of [306, 329, 372, 900])
      expect(lineShape("rail", room, TOLD)).toMatchObject({ whole: false, clock: false, cell: false, unsaved: false });
  });
});

describe("the phone's bar", () => {
  const cases: LineHas[] = [{}, LID, TOLD, { failed: true }, { ...LID, failed: true }];

  it("leaves nothing out from 320 px up, and never takes more than the edge has", () => {
    for (const has of cases) {
      for (let w = 320; w <= 640; w += 1) {
        const s = lineShape("row", w, has);
        expect([s.speed, s.network, s.sound], String(w)).toEqual([true, true, true]);
        expect(sum("row", w, has), String(w)).toBeLessThanOrEqual(w);
      }
      for (let room = 320 - 2 * RAIL_END; room <= 640; room += 1) {
        const s = lineShape("rail", room, has);
        expect([s.speed, s.network, s.sound], String(room)).toEqual([true, true, true]);
        expect(sum("rail", room, has), String(room)).toBeLessThanOrEqual(room);
      }
    }
  });

  it("keeps each control with its sign and its word, whatever is live or wrong, from 320 px up", () => {
    for (const form of ["row", "rail"] as const)
      for (const has of cases)
        for (const lamps of [0, 1, 2, 3])
          for (const unsaved of [false, true]) {
            const room = form === "row" ? 320 : 320 - 2 * RAIL_END;
            const { long } = lineShape(form, room, { ...has, lamps, unsaved });
            expect(sum(form, room, { ...has, lamps, unsaved })).toBeLessThanOrEqual(room);
            expect(long.view).toBeGreaterThanOrEqual(form === "row" ? 57 : 44);
            expect(long.app).toBeGreaterThanOrEqual(form === "row" ? 54 : 44);
            if (has.lid === true) expect(long.move ?? long.told).toBeGreaterThanOrEqual(form === "row" ? 47 : 44);
          }
  });

  it("gives its style sheet a length for each, the speed's and the lid's by one name whichever form they have", () => {
    expect(lineStyle(lineShape("row", 320, LID))).toMatchObject({ "--line-speed": "44px", "--line-gap": "0px" });
    expect(lineStyle(lineShape("row", 440, TOLD))).toMatchObject({ "--line-speed": "72px", "--line-move": "88px" });
  });
});
