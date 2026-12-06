// SPDX-License-Identifier: MPL-2.0
// The canvas's glyphs for its marks: within one colour no two share a shape, across colours no two share a shape and
// size; how a mark and a line are drawn over their rims.

import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { FINGER_SCALE, MarkScale, MARKS, type MarkKind } from "./glyphs";
import { CasedLine } from "./CasedLine";
import { CasedPath } from "./CasedPath";
import { HoverRing } from "./HoverRing";
import { HoverSpot } from "./HoverSpot";
import { Mark } from "./Mark";

const svg = (children: React.ReactNode) => render(<svg>{children}</svg>).container.querySelector("svg") as SVGElement;

describe("the canvas's marks", () => {
  it("are told apart by their shape within a colour, and by shape and size across colours", () => {
    const kinds = Object.keys(MARKS) as MarkKind[];
    for (const a of kinds) {
      for (const b of kinds) {
        if (a === b) continue;
        const [x, y] = [MARKS[a], MARKS[b]];
        if (x.role === y.role) expect(x.glyph, `${a} and ${b}`).not.toBe(y.glyph);
        else expect(`${x.glyph} ${String(x.size)}`, `${a} and ${b}`).not.toBe(`${y.glyph} ${String(y.size)}`);
      }
    }
    // a point's mark and a handle's in their roles' colours
    expect(MARKS.corner.role).toBe("point");
    expect(MARKS.handle.role).toBe("control");
    expect(MARKS.radius.role).toBe("control");
  });

  it("draws a mark over a dark rim and a light one, solid where selected, hollow where not", () => {
    const el = svg(
      <>
        <Mark kind="corner" at={[10, 10]} k={1} on data={{ "data-handle": "a" }} />
        <Mark kind="handle" at={[30, 10]} k={1} on={false} data={{ "data-handle": "b" }} />
        <Mark kind="radius" at={[50, 10]} k={0.5} on={false} data={{ "data-handle": "c" }} />
      </>,
    );
    const a = el.querySelector('[data-handle="a"]');
    const b = el.querySelector('[data-handle="b"]');
    const c = el.querySelector('[data-handle="c"]');
    expect(a?.tagName.toLowerCase()).toBe("rect");
    expect(a?.getAttribute("class")).toBe("fill-edit-point stroke-edit-point");
    expect(a?.getAttribute("width")).toBe("9");
    expect(b?.getAttribute("class")).toBe("fill-edit-rim-light stroke-edit-control");
    expect(b?.getAttribute("r")).toBe("3.5");
    // its rims: under it, a pixel each, taking no press
    const dark = a?.previousElementSibling;
    const light = dark?.previousElementSibling;
    expect(dark?.getAttribute("class")).toBe("fill-edit-rim-dark");
    expect(Number(dark?.getAttribute("width"))).toBe(9 + 1.5 + 2);
    expect(light?.getAttribute("class")).toBe("fill-edit-rim-light");
    expect(Number(light?.getAttribute("width"))).toBe(9 + 1.5 + 4);
    expect(dark?.getAttribute("pointer-events")).toBe("none");
    // a radius dot: a ring and the dot at its middle, its size a screen's at any zoom (a picture pixel half a screen's)
    expect(c?.getAttribute("r")).toBe("2.25");
    expect(c?.nextElementSibling?.getAttribute("class")).toBe("fill-edit-control");
    expect(c?.nextElementSibling?.getAttribute("pointer-events")).toBe("none");
  });

  it("draws every mark 1.4 times larger where the person works by touch, its rims a pixel still", () => {
    const el = svg(
      <MarkScale value={FINGER_SCALE}>
        <Mark kind="corner" at={[10, 10]} k={1} on data={{ "data-handle": "a" }} />
        <HoverRing at={[10, 10]} k={1} kind="corner" data={{ "data-ring": "" }} />
      </MarkScale>,
    );
    const a = el.querySelector('[data-handle="a"]');
    expect(Number(a?.getAttribute("width"))).toBeCloseTo(9 * 1.4, 9);
    expect(Number(a?.previousElementSibling?.getAttribute("width"))).toBeCloseTo(9 * 1.4 + 1.5 + 2, 9);
    // the hover ring as far outside the larger mark, its gap larger too
    const r = Number(/a ([\d.]+) /.exec(el.querySelector("[data-ring]")?.getAttribute("d") ?? "")?.[1]);
    expect(r).toBeCloseTo((9 * 1.4) / 2 + 0.75 + 3 * 1.4 + 1, 9);
  });

  it("shows a hovered side thickened in the points' blue, a hollow spot where a point would be added", () => {
    const el = svg(<HoverSpot d="M 0 0 L 100 0" at={[40, 0]} k={1} data={{ "data-preview": "hover" }} />);
    const side = el.querySelector('[data-preview="hover"]');
    expect(side?.getAttribute("class")).toContain("stroke-edit-point");
    expect(side?.getAttribute("stroke-width")).toBe("3");
    const spot = el.querySelector("[data-side-spot]");
    expect(spot?.getAttribute("class")).toContain("fill-edit-rim-light");
    expect(spot?.getAttribute("class")).toContain("stroke-edit-point");
    // no guides' magenta: that colour is the guides' and Reshape's reach's
    expect(el.innerHTML).not.toContain("edit-guide");
  });

  it("lays a line on a dark under-stroke a pixel wider each side; a dashed line's gaps are the under-stroke's", () => {
    const el = svg(
      <>
        <CasedPath d="M 0 0 L 10 0" role="guide" width={1} dash="6 4" data={{ "data-guide": "line" }} />
        <CasedLine a={[0, 0]} b={[0, 10]} role="mirror" width={1.5} data={{ "data-axis": "found" }} />
        <HoverRing at={[5, 5]} k={1} kind="handle" data={{ "data-preview": "hover" }} />
      </>,
    );
    const guide = el.querySelector('[data-guide="line"]');
    expect(guide?.getAttribute("class")).toBe("fill-none stroke-edit-guide");
    expect(guide?.getAttribute("stroke-dasharray")).toBe("6 4");
    expect(guide?.previousElementSibling?.getAttribute("class")).toBe("fill-none stroke-edit-rim-dark");
    expect(guide?.previousElementSibling?.getAttribute("stroke-width")).toBe("3");
    expect(guide?.previousElementSibling?.hasAttribute("stroke-dasharray")).toBe(false);
    const axis = el.querySelector('[data-axis="found"]');
    expect(axis?.getAttribute("class")).toBe("stroke-edit-mirror");
    expect(axis?.previousElementSibling?.getAttribute("stroke-width")).toBe("3.5");
    // a hovered handle's ring in the control colour
    expect(el.querySelector('[data-preview="hover"]')?.getAttribute("class")).toBe("fill-none stroke-edit-control");
  });
});
