// SPDX-License-Identifier: MPL-2.0
// How the canvas draws an outline being edited and what a tool shows: each mark the editing model lists in its glyph,
// selection, handles, the Pen's open outline, the mirror's ghosts, Reshape's reach, the radius and the selection's
// transform handles.

import { render } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";

import type { Outline } from "../../model/skin-edit/document";
import { marksOf } from "../../model/skin-edit/marks";
import type { Ghost, Preview } from "../../model/skin-edit/tools/tool";
import { TURN_KNOB_PX, type TransformId } from "../../model/skin-edit/tools/transform";
import { DrawingMarks } from "./DrawingMarks";
import { Ghosts } from "./Ghosts";
import { OutlineMarks } from "./OutlineMarks";
import { RadiusReadout } from "./RadiusReadout";
import { ReachRing } from "./ReachRing";
import { TransformHandles } from "./TransformHandles";

const svg = (children: ReactNode) => render(<svg>{children}</svg>).container.querySelector("svg") as SVGElement;

/** A key: a corner, a rounded corner, a smooth point with its handles, a corner. */
const KEY: Outline = {
  kind: "ring",
  ring: [[0, 0], [100, 0, 10], { at: [100, 100], in: [10, -20], out: [-10, 20], smooth: true }, [0, 100]],
};

describe("an outline's marks on ngfxe.skin/5", () => {
  it("draws each mark the model lists, by its glyph and its id, solid where selected, a handle's line to its point", () => {
    const show = { zoom: 2, selected: [{ kind: "point", i: 2 } as const] };
    const el = svg(<OutlineMarks outline={KEY} show={show} />);
    const ids = [...el.querySelectorAll("[data-handle]")].map((e) => e.getAttribute("data-handle"));
    // every mark of the model's, none more
    expect(new Set(ids)).toEqual(
      new Set(marksOf(KEY, show).map((m) => `${m.handle.kind}:${"i" in m.handle ? String(m.handle.i) : ""}`)),
    );
    const mark = (id: string) => el.querySelector(`[data-handle="${id}"]`);
    expect(mark("point:0")?.getAttribute("data-mark")).toBe("corner");
    expect(mark("point:1")?.getAttribute("data-mark")).toBe("rounded");
    expect(mark("point:2")?.getAttribute("data-mark")).toBe("smooth");
    expect(mark("point:2")?.getAttribute("data-kind")).toBe("smooth");
    // the selected point solid, the others hollow
    expect(mark("point:2")?.hasAttribute("data-on")).toBe(true);
    expect(mark("point:0")?.hasAttribute("data-on")).toBe(false);
    expect(mark("point:2")?.getAttribute("class")).toContain("fill-edit-point");
    expect(mark("point:0")?.getAttribute("class")).toContain("fill-edit-rim-light");
    // its handles orange, each with its line from the point
    expect(mark("in:2")?.getAttribute("data-mark")).toBe("handle");
    expect(mark("out:2")?.getAttribute("class")).toContain("stroke-edit-control");
    const line = el.querySelector('[data-handle-line="out:2"]');
    expect([
      line?.getAttribute("x1"),
      line?.getAttribute("y1"),
      line?.getAttribute("x2"),
      line?.getAttribute("y2"),
    ]).toEqual(["100", "100", "90", "120"]);
    // as wide as the other cased lines, so its orange reads over its casing
    expect(line?.getAttribute("stroke-width")).toBe("1.5");
    // the points over the handles: what lies on top is what a press takes first
    const order = [...el.querySelectorAll("[data-handle]")].map((e) => e.getAttribute("data-handle"));
    expect(order.indexOf("point:2")).toBeGreaterThan(order.indexOf("out:2"));
    // every mark cased
    for (const e of el.querySelectorAll("[data-handle]"))
      expect(e.previousElementSibling?.hasAttribute("data-casing")).toBe(true);
  });

  it("turns a rounded corner's glyph to face the corner it rounds, and prefixes a hole's marks", () => {
    // a box with its top right corner rounded: both of its sides straight
    const box: Outline = {
      kind: "ring",
      ring: [
        [0, 0],
        [100, 0, 10],
        [100, 100],
        [0, 100],
      ],
    };
    const el = svg(<OutlineMarks outline={box} show={{ zoom: 1, selected: [] }} prefix="hole-" />);
    const rounded = el.querySelector('[data-handle="hole-point:1"]');
    expect(rounded?.tagName.toLowerCase()).toBe("path");
    // its rounded corner (the quadratic's control point) further toward (100, 0) than its middle
    const m = marksOf(box, { zoom: 1, selected: [] }).find((x) => x.handle.kind === "point" && x.handle.i === 1);
    const q = /Q ([\d.-]+) ([\d.-]+)/.exec(rounded?.getAttribute("d") ?? "");
    const at = m?.at ?? [0, 0];
    const toCorner = Math.hypot(100 - at[0], 0 - at[1]);
    // on the arc's middle, off the corner
    expect(toCorner).toBeGreaterThan(1);
    expect(Math.hypot(100 - Number(q?.[1]), 0 - Number(q?.[2]))).toBeLessThan(toCorner);
  });
});

describe("what a tool shows on ngfxe.skin/5", () => {
  it("draws the Pen's outline open, its points' marks, its rubber band to the pointer and its close ring", () => {
    const preview: Preview = {
      outline: {
        kind: "ring",
        ring: [
          [0, 0],
          [100, 0],
          [100, 100],
        ],
      },
      drawing: true,
      open: [10, 90],
      close: [0, 0],
    };
    const el = svg(<DrawingMarks preview={preview} zoom={2} />);
    const drawing = el.querySelector('[data-handles="drawing"]');
    expect([...(drawing?.querySelectorAll("[data-handle]") ?? [])].map((e) => e.getAttribute("data-handle"))).toEqual([
      "point:0",
      "point:1",
      "point:2",
    ]);
    expect(drawing?.querySelector('[data-drawing="open"]')?.getAttribute("d")).toBe("M 0 0 L 100 0 L 100 100");
    const band = drawing?.querySelector("[data-rubber-band]");
    expect([
      band?.getAttribute("x1"),
      band?.getAttribute("y1"),
      band?.getAttribute("x2"),
      band?.getAttribute("y2"),
    ]).toEqual(["100", "100", "10", "90"]);
    expect(band?.getAttribute("stroke-dasharray")).toBe("4 3");
    // the close ring cased as a mark is: a dark rim, and a light one outside it, so that it reads on a dark body
    const close = drawing?.querySelector("[data-close-ring]");
    expect(close?.getAttribute("class")).toContain("stroke-edit-point");
    expect(close?.previousElementSibling?.getAttribute("class")).toContain("stroke-edit-rim-dark");
    expect(close?.previousElementSibling?.previousElementSibling?.getAttribute("class")).toContain(
      "stroke-edit-rim-light",
    );
    // a box being drawn: dashed, closed, no marks
    const box = svg(<DrawingMarks preview={{ outline: { kind: "box", box: [0, 0, 10, 10] } }} zoom={1} />);
    expect(box.querySelector("[data-drawing]")?.getAttribute("stroke-dasharray")).toBe("4 3");
    expect(box.querySelector('[data-handles="drawing"]')).toBeNull();
    expect(svg(<DrawingMarks preview={null} zoom={1} />).children).toHaveLength(0);
  });

  it("draws mirror mode's ghosts dashed teal by their partner, and Reshape's reach in magenta", () => {
    const ghosts: Ghost[] = [
      { ref: { look: 0, view: 0, kind: "key", index: 6 }, outline: KEY },
      { outline: { kind: "box", box: [0, 0, 5, 5] } },
    ];
    const el = svg(
      <>
        <Ghosts ghosts={ghosts} />
        <ReachRing ring={{ at: [50, 50], r: 12 }} />
      </>,
    );
    expect(el.querySelector('[data-mirror-ghost="key:6"]')?.getAttribute("class")).toContain("stroke-edit-mirror");
    expect(el.querySelector('[data-mirror-ghost="drawing"]')?.getAttribute("stroke-dasharray")).toBe("5 3");
    const reach = el.querySelector("[data-reach-ring]");
    expect(reach?.getAttribute("class")).toContain("stroke-edit-guide");
    expect(reach?.getAttribute("d")).toMatch(/^M 38 50 a 12 12 /);
    expect(svg(<ReachRing ring={null} />).children).toHaveLength(0);
  });

  it("says the radius beside its dot, over the canvas where its place is on the screen", () => {
    const { container } = render(
      <RadiusReadout readout={{ at: [10, 20], words: "4.1 px" }} toScreen={([x, y]) => [x * 2, y * 2]} />,
    );
    const chip = container.querySelector<HTMLElement>("[data-radius-readout]");
    expect(chip?.textContent).toBe("4.1 px");
    // 12 px right of its dot, its foot on the dot's height
    expect([chip?.style.left, chip?.style.top]).toEqual(["32px", "40px"]);
    // a mark where it would stand: the dot's other side
    const left = render(
      <RadiusReadout
        readout={{ at: [50, 20], words: "4.1 px" }}
        toScreen={([x, y]) => [x * 2, y * 2]}
        avoid={[[120, 32]]}
        room={[0, 0, 400, 300]}
      />,
    ).container.querySelector<HTMLElement>("[data-radius-readout]");
    expect(left?.style.left).toBe("88px");
    expect(left?.className).toMatch(/-translate-x-full/);
  });

  it("draws the selection's transform handles: eight white squares and the turn knob with its line", () => {
    const ids: TransformId[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];
    const handles = [
      ...ids.map((id, i) => ({ id, at: [i * 10, 0] as const })),
      { id: "turn" as const, at: [10, -TURN_KNOB_PX / 2] as const },
    ];
    const el = svg(<TransformHandles handles={handles} zoom={2} />);
    expect([...el.querySelectorAll("[data-transform]")].map((e) => e.getAttribute("data-transform"))).toEqual([
      ...ids,
      "turn",
    ]);
    expect(el.querySelector('[data-transform="ne"]')?.getAttribute("data-mark")).toBe("box");
    expect(el.querySelector('[data-transform="turn"]')?.getAttribute("data-mark")).toBe("turn");
    const line = el.querySelector("[data-transform-line]");
    expect([line?.getAttribute("x1"), line?.getAttribute("y2")]).toEqual(["10", String(-TURN_KNOB_PX / 2)]);
    expect(line?.getAttribute("class")).toBe("stroke-edit-rim-light");
    expect(svg(<TransformHandles handles={[]} zoom={1} />).children).toHaveLength(0);
    // one shape's outline shows what its handles scale; a group's extent is outlined, dashed, neutral
    expect(el.querySelector("[data-selection-box]")).toBeNull();
    const group = svg(<TransformHandles handles={handles} zoom={2} group />).querySelector("[data-selection-box]");
    expect(group?.getAttribute("d")).toBe("M 0 0 L 20 0 L 40 0 L 60 0 Z");
    expect(group?.getAttribute("stroke-dasharray")).toBe("4 3");
    expect(group?.getAttribute("class")).toContain("stroke-edit-rim-light");
  });
});
