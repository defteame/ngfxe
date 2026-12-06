// SPDX-License-Identifier: MPL-2.0
// ngfxe's wordmark: the lettering's box (27 x 8 cells, what the pages size it by), its cells as the font has them, one
// path of whole cells, crisp and hidden from screen readers.

import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { COLUMNS, ROWS, WORDMARK_PATH, Wordmark } from "./wordmark";

/** The cells the path draws (each `M x y h w v1 h-w z` a run of cells), as `x,y` strings. */
function cells(d: string): Set<string> {
  const out = new Set<string>();
  for (const m of d.matchAll(/M(\d+) (\d+)h(\d+)v1h-\d+z/g)) {
    const [x, y, w] = [Number(m[1]), Number(m[2]), Number(m[3])];
    for (let i = 0; i < w; i++) out.add(`${x + i},${y}`);
  }
  return out;
}

describe("ngfxe's wordmark", () => {
  it("is 27 x 8 cells, every run of the path a whole number of them", () => {
    expect([COLUMNS, ROWS]).toEqual([27, 8]);
    expect(WORDMARK_PATH.replace(/M\d+ \d+h\d+v1h-\d+z/g, "")).toBe("");
    const all = cells(WORDMARK_PATH);
    for (const c of all) {
      const [x = -1, y = -1] = c.split(",").map(Number);
      expect(x >= 0 && x < COLUMNS && y >= 0 && y < ROWS, c).toBe(true);
    }
    // the font's cells: n 20, g 21, f 15, x 19, e 18
    expect(all.size).toBe(93);
  });

  it("draws the font's letters: the x-height 5 rows, f two above it, g one below", () => {
    const rowsOf = (x0: number, x1: number) =>
      [...cells(WORDMARK_PATH)].map((c) => c.split(",").map(Number)).filter(([x = 0]) => x >= x0 && x < x1);
    const span = (x0: number, x1: number) => {
      const ys = rowsOf(x0, x1).map(([, y = 0]) => y);
      return [Math.min(...ys), Math.max(...ys)];
    };
    expect(span(0, 5)).toEqual([2, 6]); // n
    expect(span(6, 11)).toEqual([2, 7]); // g
    expect(span(12, 15)).toEqual([0, 6]); // f
    expect(span(16, 21)).toEqual([2, 6]); // x
    expect(span(22, 27)).toEqual([2, 6]); // e
  });

  it("renders one crisp path in the text's colour, hidden from screen readers", () => {
    const html = renderToStaticMarkup(createElement(Wordmark, { className: "h-4 w-[54px]" }));
    expect(html).toContain('aria-hidden="true"');
    expect(html).toContain('shape-rendering="crispEdges"');
    expect(html).toContain('fill="currentColor"');
    expect(html).toContain(`viewBox="0 0 ${COLUMNS} ${ROWS}"`);
    expect(html).toContain('class="h-4 w-[54px]"');
    expect(html.match(/<path /g)).toHaveLength(1);
    expect(html).not.toMatch(/<text|style=/);
  });
});
