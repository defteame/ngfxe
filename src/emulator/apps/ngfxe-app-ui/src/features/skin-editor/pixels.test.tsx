// SPDX-License-Identifier: MPL-2.0
// What helps the eye at the canvas's close zooms: a photo's pixel grid from 8:1 (never a drawing's), the loupe under a
// finger's or a pen's still press (never a mouse's), and the pointer's readout in pixels and millimetres.

import { act, render, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { loupeDisc, rasterPicture, readoutWords, sizeWords, useLoupe } from "./pixels";
import { Loupe } from "./Loupe";
import { PixelGrid } from "./PixelGrid";
import { NO_INSET } from "./viewport";

describe("the pixel grid", () => {
  it("rules a photo's pixels from 8:1 over the part shown, and never a drawing's", () => {
    expect(rasterPicture("front.webp")).toBe(true);
    expect(rasterPicture("front.png")).toBe(true);
    expect(rasterPicture("demo/front.svg")).toBe(false);
    expect(rasterPicture("Front.SVG")).toBe(false);
    const grid = (zoom: number, shown: number[]) =>
      render(
        <svg>
          <PixelGrid zoom={zoom} shown={shown} size={[600, 1400]} />
        </svg>,
      ).container.querySelector("[data-pixel-grid]");
    expect(grid(4, [100, 100, 200, 200])).toBeNull();
    const at8 = grid(8, [-10.5, 100.2, 150.7, 2000]);
    // whole pixels, held to the picture
    const rect = at8?.querySelector("rect");
    expect([
      rect?.getAttribute("x"),
      rect?.getAttribute("y"),
      rect?.getAttribute("width"),
      rect?.getAttribute("height"),
    ]).toEqual(["0", "100", "151", "1300"]);
    // a pixel's cell, its lines a screen pixel wide in both rims' colours
    const pattern = at8?.querySelector("pattern");
    expect(pattern?.getAttribute("width")).toBe("1");
    expect(rect?.getAttribute("fill")).toBe(`url(#${pattern?.getAttribute("id") ?? ""})`);
    const lines = [...(pattern?.querySelectorAll("path") ?? [])];
    expect(lines.map((l) => l.getAttribute("stroke-width"))).toEqual(["0.125", "0.125"]);
    expect(lines.map((l) => l.getAttribute("class"))).toEqual(["stroke-edit-rim-dark/30", "stroke-edit-rim-light/30"]);
  });
});

describe("the loupe", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows under a finger's or a pen's press held still for 150 ms, follows it, and goes with it; never a mouse's", () => {
    const { result } = renderHook(() => useLoupe());
    act(() => {
      result.current.down("mouse", [100, 100]);
      vi.advanceTimersByTime(500);
    });
    expect(result.current.at).toBeNull();
    act(() => {
      result.current.down("touch", [100, 100]);
      vi.advanceTimersByTime(100);
      // a stray past 4 px: the wait begins again
      result.current.move([110, 100]);
      vi.advanceTimersByTime(100);
    });
    expect(result.current.at).toBeNull();
    act(() => {
      vi.advanceTimersByTime(60);
    });
    expect(result.current.at).toEqual([110, 100]);
    act(() => {
      result.current.move([130, 120]);
    });
    expect(result.current.at).toEqual([130, 120]);
    act(() => {
      result.current.end();
    });
    expect(result.current.at).toBeNull();
    act(() => {
      result.current.down("pen", [50, 50]);
      vi.advanceTimersByTime(150);
    });
    expect(result.current.at).toEqual([50, 50]);
  });

  it("draws the canvas again magnified about the press, above it, a cross at its middle", () => {
    const { container } = render(<Loupe at={[200, 300]} box={[800, 600]} inset={NO_INSET} source="drawn" />);
    const loupe = container.querySelector("[data-loupe]");
    expect(loupe?.querySelector("use")?.getAttribute("href")).toBe("#drawn");
    expect(loupe?.querySelector("g")?.getAttribute("transform")).toBe("translate(60 60) scale(3) translate(-200 -300)");
    // above the press
    expect((loupe as SVGElement | null)?.style.top).toBe(`${String(300 - 96 - 60)}px`);
    // near the canvas's top: below it
    const low = render(
      <Loupe at={[20, 40]} box={[800, 600]} inset={NO_INSET} source="drawn" />,
    ).container.querySelector("[data-loupe]");
    expect((low as SVGElement | null)?.style.top).toBe(`${String(40 + 96 - 60)}px`);
    expect((low as SVGElement | null)?.style.left).toBe("0px");
  });

  it("stays clear of the canvas's bars, its caption on its far side from the finger", () => {
    const inset = { left: 60, top: 56, right: 0, bottom: 48 };
    // under the top bar's edge above the press: below it, right of the strip
    const { cx, cy, r } = loupeDisc([70, 150], [800, 600], inset);
    expect(cx - r).toBeGreaterThanOrEqual(60);
    expect(cy).toBe(150 + 96);
    // room neither above nor below: beside the press
    const side = loupeDisc([300, 150], [800, 300], inset);
    expect(side.cx).toBe(300 + 96);
    expect(side.cy - side.r).toBeGreaterThanOrEqual(56);
    const { container } = render(
      <Loupe
        at={[200, 300]}
        box={[800, 600]}
        inset={inset}
        source="drawn"
        caption={{ words: "4.1 px", role: "control" }}
      />,
    );
    // the disc above the press: its caption above it, never between it and the finger
    const caption = container.querySelector<HTMLElement>("[data-loupe-caption]");
    expect(caption?.textContent).toBe("4.1 px");
    expect(caption?.style.top).toBe(`${String(300 - 96 - 60 - 4)}px`);
    expect(caption?.className).toMatch(/-translate-y-full/);
    // the disc below the press: its caption below it
    expect(loupeDisc([300, 100], [800, 600], inset).captionAbove).toBe(false);
  });

  it("keeps its caption inside the canvas: to the disc's edge where the disc stands at the canvas's edge", () => {
    const inset = { left: 60, top: 56, right: 0, bottom: 48 };
    // in the middle: centred on the disc
    expect(loupeDisc([400, 300], [800, 600], inset).captionAlign).toBe("middle");
    // at the right edge: from the disc's right edge leftwards; at the strip's edge, from its left edge
    expect(loupeDisc([790, 300], [800, 600], inset).captionAlign).toBe("end");
    expect(loupeDisc([70, 300], [800, 600], inset).captionAlign).toBe("start");
    const { container } = render(
      <Loupe
        at={[790, 300]}
        box={[800, 600]}
        inset={inset}
        source="drawn"
        caption={{ words: "63 × 63 px · 6.3 × 6.3 mm", role: "point" }}
      />,
    );
    const caption = container.querySelector<HTMLElement>("[data-loupe-caption]");
    // its right edge the disc's, the canvas's right edge
    expect(caption?.style.left).toBe("800px");
    expect(caption?.className).toMatch(/-translate-x-full/);
  });

  it("is wanted only for a drag that places a point", () => {
    const { result } = renderHook(() => useLoupe());
    act(() => {
      result.current.down("touch", [100, 100], false);
      vi.advanceTimersByTime(200);
    });
    expect(result.current.at).toBeNull();
  });
});

describe("the readout", () => {
  it("says the pointer's place in the picture's pixels, and in millimetres where the view has a scale", () => {
    expect(readoutWords([305.42, 512.1], null)).toBe("x 305.4, y 512.1 px");
    expect(readoutWords([305.42, 512.1], 0.1)).toBe("x 305.4, y 512.1 px · 30.5, 51.2 mm");
  });

  it("says a box's size while it is drawn, in millimetres too where the view has a scale", () => {
    expect(sizeWords(54.2, 45.8, null)).toBe("54 × 46 px");
    expect(sizeWords(54.2, 45.8, 0.1)).toBe("54 × 46 px · 5.4 × 4.6 mm");
  });
});
