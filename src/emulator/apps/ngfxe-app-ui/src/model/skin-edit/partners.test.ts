// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { testPackage } from "../../test/skinDoc";
import { docOf, withOutline, type ShapeRef, type SkinDoc } from "./document";
import { mirrored } from "./mirror-map";
import {
  answerFrom,
  keysByName,
  linkAnswers,
  linkOf,
  linksOf,
  noAnswerWords,
  partnerOf,
  shortName,
  viewAxisOf,
} from "./partners";

const FRONT = { look: 0, view: 0 } as const;
const at = (kind: ShapeRef["kind"], index: number): ShapeRef => ({ ...FRONT, kind, index });
const doc = (): SkinDoc => docOf(testPackage());

describe("the view's plane", () => {
  it("is found from the named keys and lies through the keypad's middle", () => {
    const d = doc();
    const v = viewAxisOf(d, FRONT);
    const m = mirrored(v.axis, [100, 600]);
    expect(m[0]).toBeCloseTo(500, 6);
    expect(m[1]).toBeCloseTo(600, 6);
    expect(v.words.length).toBeGreaterThan(0);
    expect([...keysByName(d, FRONT).keys()]).toEqual(["1", "2", "3", "power"]);
  });
});

describe("who answers whom", () => {
  it("named pairs, the middle column, caps and the rest by their geometry", () => {
    const d = doc();
    const links = linksOf(d, FRONT, viewAxisOf(d, FRONT).axis);
    // keys 1 and 3 a named pair, answering in reverse (both drawn the same way round)
    const one = linkOf(links, at("key", 0));
    expect(one?.kind).toBe("pair");
    expect(one !== undefined && linkAnswers(one)).toBe(true);
    expect(one?.own?.reversed).toBe(true);
    expect(one !== undefined && partnerOf(one, at("key", 0))).toEqual(at("key", 2));
    // key 2 and the cap of up and down their own partners
    expect(linkOf(links, at("key", 1))?.kind).toBe("self");
    expect(linkOf(links, at("cap", 0))?.kind).toBe("self");
    expect(linkOf(links, at("cap", 0))?.hole).not.toBeNull();
    // the lights, the move, the screen and the cutout's hole by their geometry, each its own mirror image
    for (const s of [at("light", 0), at("light", 1), at("move", 0), at("screen", 0), at("hole", 0)]) {
      const l = linkOf(links, s);
      expect(l?.kind).toBe("self");
      expect(l !== undefined && linkAnswers(l)).toBe(true);
    }
    expect(linkOf(links, at("screen", 0))?.box).toBe(true);
    // the pinned power key, alone at the top right, has no partner
    expect(linkOf(links, at("key", 3))).toBeUndefined();
  });

  it("a pair that does not answer says why, and is seen from either side", () => {
    const base = doc();
    const d = withOutline(base, at("key", 2), {
      kind: "ring",
      ring: [
        [423, 600],
        [500, 600],
        [500, 650],
        [420, 650],
      ],
    });
    const links = linksOf(d, FRONT, viewAxisOf(base, FRONT).axis);
    const l = linkOf(links, at("key", 0));
    expect(l !== undefined && linkAnswers(l)).toBe(false);
    expect(l?.why).toEqual({ why: "off", at: 1, px: 3 });
    expect(noAnswerWords(l?.why ?? { why: "count", a: 0, b: 0 }, "1", "3")).toBe(
      "3 is 3.0 px off 1's mirror image at point 2",
    );
    expect(noAnswerWords({ why: "count", a: 8, b: 9 }, "4", "6")).toBe("6 has 9 points, 4 has 8");
    // from key 3's side a pair in reverse answers the same way
    const ok = linkOf(linksOf(base, FRONT, viewAxisOf(base, FRONT).axis), at("key", 0));
    if (ok === undefined) throw new Error("a link");
    expect(answerFrom(ok, at("key", 2), 4)).toEqual(ok.own);
    expect(answerFrom({ ...ok, own: { c: 1, reversed: false, off: 0 } }, at("key", 2), 4)?.c).toBe(3);
  });

  it("names a shape as mirror mode's words do", () => {
    const d = doc();
    expect(shortName(d, at("key", 0))).toBe("1");
    expect(shortName(d, at("cap", 0))).toBe("cap up and down");
    expect(shortName(d, at("light", 0))).toBe("light keypad");
    expect(shortName(d, at("hole", 0))).toBe("hole");
  });
});
