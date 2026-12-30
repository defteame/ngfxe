// SPDX-License-Identifier: MPL-2.0
// The signs on the page's keys (`./marks.ts`): each inside its box and as large as the others on a key, a name beside
// those alone that say nothing by themselves, and the ones the phones print on their keys (`Face.marks`) all drawn.

import { KEY_FACES } from "@ngfxe/core/key-faces";
import { describe, expect, it } from "vitest";

import { keyInfo, KEYS, ownMark, type LineMark, type Mark } from "./keys";
import { CHEVRON, markFilled, markLines, markPlace, markWord } from "./marks";

const OF_PHONES = KEY_FACES.flatMap((f) => f.names.flatMap((name) => ownMark(name, f) ?? []));
/** Whether a sign is one of the list, no handset, chevron or bar. */
const isLine = (m: Mark | undefined): m is LineMark =>
  m !== undefined && m !== "bar" && m !== "call" && m !== "end" && !Object.keys(CHEVRON).includes(m);
const DRAWN: readonly LineMark[] = [...new Set([...KEYS.map((k) => k.mark), ...OF_PHONES].filter(isLine))];

/** The ends of a path's lines and curves. */
function ends(d: string): [number, number][] {
  const out: [number, number][] = [];
  let [x, y] = [0, 0];
  for (const [, step = "", said = ""] of d.matchAll(/([A-Z])([^A-Z]*)/g)) {
    const n = (said.match(/-?[\d.]+/g) ?? []).map(Number);
    const each = { M: 2, L: 2, H: 1, V: 1, Q: 4, C: 6, A: 7, Z: 0 }[step];
    expect(each, `${step} in ${d}`).toBeDefined();
    for (let i = 0; each !== undefined && each > 0 && i < n.length; i += each) {
      const last = n.slice(i, i + each);
      if (step === "H") x = last[0] ?? x;
      else if (step === "V") y = last[0] ?? y;
      else [x, y] = [last.at(-2) ?? x, last.at(-1) ?? y];
      out.push([x, y]);
    }
  }
  return out;
}

describe("the signs on the keys", () => {
  it.each(DRAWN)("%s: is inside its box of 24, a phone's own an area", (mark) => {
    const all = ends(markLines(mark));
    expect(all.length).toBeGreaterThan(1);
    for (const at of all.flat()) {
      expect(at).toBeGreaterThanOrEqual(2.9);
      expect(at).toBeLessThanOrEqual(21.1);
    }
    if (OF_PHONES.some((m) => m === mark)) expect(markFilled(mark)).toBe(true);
  });

  it("are one size on a drawn phone's keys, their middles on the keys'", () => {
    for (const mark of DRAWN) {
      const { transform } = markPlace(mark, 100, 60, 4);
      const [x = NaN, y = NaN, s = NaN] = (transform.match(/-?[\d.]+/g) ?? []).map(Number);
      const all = ends(markLines(mark));
      const [xs, ys] = [all.map(([at]) => x + at * s), all.map(([, at]) => y + at * s)];
      expect(Math.max(...ys) - Math.min(...ys), mark).toBeLessThanOrEqual(23);
      expect(Math.min(...xs), mark).toBeGreaterThan(100 - 16);
      expect(Math.max(...xs), mark).toBeLessThan(100 + 16);
    }
  });

  it("have the key's name beside those that say nothing by themselves, past the sign's own ends", () => {
    const said = DRAWN.filter((m) => markWord(m) !== undefined);
    expect(said.toSorted()).toEqual(["dot_high", "dot_low"]);
    for (const mark of said) {
      const [top, foot] = markWord(mark)?.ink ?? [NaN, NaN];
      for (const [, y] of ends(markLines(mark))) {
        expect(y, mark).toBeGreaterThanOrEqual(top);
        expect(y, mark).toBeLessThanOrEqual(foot);
      }
    }
    // the higher dot over its key's name, the lower one under it
    expect([markWord("dot_high")?.at, markWord("dot_low")?.at]).toEqual(["under", "over"]);
  });
});

describe("a phone's own signs", () => {
  it("are on keys a person presses, and the usual sign stays with the name for every other phone", () => {
    const own = KEY_FACES.filter((f) => f.names.some((name) => ownMark(name, f)));
    expect(own.length).toBeGreaterThan(0);
    for (const f of own)
      f.names.forEach((name, k) => {
        if (ownMark(name, f) !== undefined) expect(f.kinds[k], `${f.title}: ${name}`).toBe("press");
      });
    expect(ownMark("menu", { names: ["menu"] })).toBeUndefined();
    expect(ownMark("no-such-key", own[0])).toBeUndefined();
    expect(keyInfo("menu")?.mark).toBe("menu");
  });
});
