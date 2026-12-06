// SPDX-License-Identifier: MPL-2.0
// The canvas's bars: what they cover of the canvas is measured from where they are laid out, with a gap beyond each; a
// bar with no size counts for nothing; a short bar at the right (the findings' drawer) leaves the room beside it or
// below it, whichever fits the frame the larger, and keeps that choice while it stays open and the canvas keeps its size.

import { render } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { resized, watchResizes } from "../../test/resize";
import { useBarsInset } from "./CanvasBars";
import type { Inset, Loose } from "./viewport";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** Each element's box by its mark: the canvas 800 by 600 at (100, 50); the bars as laid out over it. */
const BOXES: Record<string, [number, number, number, number]> = {
  area: [100, 50, 800, 600],
  left: [112, 62, 40, 300],
  top: [156, 62, 160, 36],
  bottom: [112, 600, 776, 38],
  none: [0, 0, 0, 0],
  // a narrow canvas, 420 by 1000 at (100, 50), its strip, bar and foot, and a drawer at its top right
  narrow: [100, 50, 420, 1000],
  narrowLeft: [112, 62, 40, 600],
  narrowBottom: [112, 1000, 400, 38],
  drawer: [400, 110, 116, 130],
  // the drawer over the 800 by 600 canvas
  wideDrawer: [600, 110, 290, 130],
  // the zoom's cluster in the foot's right corner
  zoom: [700, 600, 180, 38],
};

function Drawer({
  seen,
  narrow,
  aspect,
  edgesSeen,
  open = true,
}: {
  seen: (i: Inset) => void;
  narrow: boolean;
  aspect: number;
  edgesSeen?: (i: Inset) => void;
  open?: boolean;
}) {
  const area = useRef<HTMLDivElement>(null);
  const { inset, edges } = useBarsInset(area, undefined, aspect);
  seen(inset);
  edgesSeen?.(edges);
  return (
    <div>
      <div ref={area} data-box={narrow ? "narrow" : "area"} />
      <div data-canvas-bar="left" data-box={narrow ? "narrowLeft" : "left"} />
      <div data-canvas-bar="top" data-box="top" />
      <div data-canvas-bar="bottom" data-box={narrow ? "narrowBottom" : "bottom"} />
      {open ? <div data-canvas-bar="right" data-box={narrow ? "drawer" : "wideDrawer"} /> : null}
    </div>
  );
}

function Probe({ seen, empty = false }: { seen: (i: Inset) => void; empty?: boolean }) {
  const area = useRef<HTMLDivElement>(null);
  const { inset } = useBarsInset(area);
  seen(inset);
  return (
    <div>
      <div ref={area} data-box="area" />
      <div data-canvas-bar="left" data-box={empty ? "none" : "left"} />
      <div data-canvas-bar="top" data-box="top" />
      <div data-canvas-bar="bottom" data-box="bottom" />
    </div>
  );
}

function Foot({ seen }: { seen: (inset: Inset, loose: Loose) => void }) {
  const area = useRef<HTMLDivElement>(null);
  const { inset, loose } = useBarsInset(area);
  seen(inset, loose);
  return (
    <div>
      <div ref={area} data-box="area" />
      <div data-canvas-bar="bottom" data-box="bottom">
        <div data-box="none" />
        <div data-box="zoom" />
      </div>
    </div>
  );
}

describe("the canvas's bars", () => {
  it("say what they cover of the canvas at its edges, a gap beyond each", () => {
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const [x, y, w, h] = BOXES[this.getAttribute("data-box") ?? "none"] ?? [0, 0, 0, 0];
      return { x, y, left: x, top: y, width: w, height: h, right: x + w, bottom: y + h, toJSON: () => ({}) };
    });
    let last: Inset | null = null;
    render(
      <Probe
        seen={(i) => {
          last = i;
        }}
      />,
    );
    // the left bar's right edge at 152 (52 into the canvas), the top bar's foot at 98 (48), the foot's top at 600 (50
    // from the canvas's foot at 650), each with a 4 px gap
    expect(last).toEqual({ left: 56, top: 52, right: 0, bottom: 54 });
    // a bar with no size counts for nothing
    render(
      <Probe
        empty
        seen={(i) => {
          last = i;
        }}
      />,
    );
    expect(last).toEqual({ left: 0, top: 52, right: 0, bottom: 54 });
  });

  it("say the room without the foot's band and what each part of the foot covers, for a fit beside them", () => {
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const [x, y, w, h] = BOXES[this.getAttribute("data-box") ?? "none"] ?? [0, 0, 0, 0];
      return { x, y, left: x, top: y, width: w, height: h, right: x + w, bottom: y + h, toJSON: () => ({}) };
    });
    let last: [Inset, Loose] | null = null;
    render(
      <Foot
        seen={(i, l) => {
          last = [i, l];
        }}
      />,
    );
    // the foot's band as ever (50 from the canvas's foot, and a gap); without it none; its one part with a size, in the
    // canvas's own pixels
    expect(last).toEqual([
      { left: 0, top: 0, right: 0, bottom: 54 },
      { inset: { left: 0, top: 0, right: 0, bottom: 0 }, floats: [[600, 550, 180, 38]] },
    ]);
  });

  it("fit a tall frame below a short drawer in a narrow canvas, and beside it in a wide one", () => {
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const [x, y, w, h] = BOXES[this.getAttribute("data-box") ?? "none"] ?? [0, 0, 0, 0];
      return { x, y, left: x, top: y, width: w, height: h, right: x + w, bottom: y + h, toJSON: () => ({}) };
    });
    let last: Inset | null = null;
    const seen = (i: Inset) => {
      last = i;
    };
    // a frame 0.4 as wide as it is tall: beside the drawer a strip 240 wide, below it 364 by 752; below it is
    let edges: Inset | null = null;
    render(
      <Drawer
        seen={seen}
        narrow
        aspect={0.4}
        edgesSeen={(i) => {
          edges = i;
        }}
      />,
    );
    expect(last).toEqual({ left: 56, top: 194, right: 0, bottom: 54 });
    // the drawer itself laid by the bars' edges, below the top bar, not below itself
    expect(edges).toEqual({ left: 56, top: 52, right: 0, bottom: 54 });
    // in the 800 by 600 canvas: beside it 440 by 494, below it 744 by 352; beside it is, as before
    render(<Drawer seen={seen} narrow={false} aspect={0.4} />);
    expect(last).toEqual({ left: 56, top: 52, right: 304, bottom: 54 });
  });

  it("keep a drawer's choice while it stays open, and choose again as it opens and as the canvas changes size", () => {
    watchResizes();
    const boxes = { ...BOXES };
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const [x, y, w, h] = boxes[this.getAttribute("data-box") ?? "none"] ?? [0, 0, 0, 0];
      return { x, y, left: x, top: y, width: w, height: h, right: x + w, bottom: y + h, toJSON: () => ({}) };
    });
    let last: Inset | null = null;
    const seen = (i: Inset) => {
      last = i;
    };
    const { rerender } = render(<Drawer seen={seen} narrow aspect={0.4} />);
    expect(last).toEqual({ left: 56, top: 194, right: 0, bottom: 54 });
    // the drawer 500 tall (more findings): beside it would fit the frame the larger now (600 to 382); below it stays
    boxes.drawer = [400, 110, 116, 500];
    resized();
    expect(last).toEqual({ left: 56, top: 564, right: 0, bottom: 54 });
    // closed, then opened again: chosen again, beside it
    rerender(<Drawer seen={seen} narrow aspect={0.4} open={false} />);
    resized();
    expect(last).toEqual({ left: 56, top: 52, right: 0, bottom: 54 });
    rerender(<Drawer seen={seen} narrow aspect={0.4} />);
    resized();
    expect(last).toEqual({ left: 56, top: 52, right: 124, bottom: 54 });
    // 130 tall again: below it would fit the larger (752 to 600); beside it stays
    boxes.drawer = [400, 110, 116, 130];
    resized();
    expect(last).toEqual({ left: 56, top: 52, right: 124, bottom: 54 });
    // the canvas 10 wider: chosen again, below it
    boxes.narrow = [100, 50, 430, 1000];
    resized();
    expect(last).toEqual({ left: 56, top: 194, right: 0, bottom: 54 });
  });
});
