// SPDX-License-Identifier: MPL-2.0
// The screen's canvas in a box its view turns (a phone photographed on its side): laid in the box turned about its
// corner, a quarter turn its height across, each corner of the canvas on a corner of the box. A monochrome display's
// canvas, larger than the box by its glass on every side. And a screen drawn smaller than its pixels, which the view is
// told, and a colour one in a picture cut through there, without a black of its own.

import { createElement } from "react";
import { describe, expect, it, vi } from "vitest";

import { renderIn, started, testPhoneUi } from "../../../test/harness";
import { barFace, GLASS, monoFace } from "../../../test/skins";
import { PhoneUiContext } from "../PhoneUi";
import { Lcd, placed, roundInPicture, roundOf, roundStyle, shownSmaller, turned } from "./Lcd";

/** Where a point `(x, y)` of the canvas lands in the box under a `translate(tx, ty) rotate(deg)` transform. */
function land(t: Record<string, string>, x: number, y: number): [number, number] {
  const m = /translate\((-?[\d.]+)(?:px)?, (-?[\d.]+)(?:px)?\) rotate\((\d+)deg\)/.exec(t.transform ?? "");
  const [tx, ty, deg] = [Number(m?.[1]), Number(m?.[2]), Number(m?.[3])];
  const r = (deg * Math.PI) / 180;
  const [c, s] = [Math.round(Math.cos(r)), Math.round(Math.sin(r))];
  return [tx + c * x - s * y, ty + s * x + c * y];
}

describe("a turned screen", () => {
  it("fills its box unturned, and turned lays its canvas corner to corner in it", () => {
    expect(turned(0, 160, 128)).toBeNull();
    // a box 160 wide and 128 high: a quarter turn's canvas is 128 wide and 160 high
    for (const rotate of [90, 180, 270]) {
      const [w, h] = [160, 128];
      const t = turned(rotate, w, h);
      if (t === null) throw new Error("turned");
      const cw = Number.parseFloat(t.width ?? "0");
      const ch = Number.parseFloat(t.height ?? "0");
      expect([cw, ch]).toEqual(rotate === 180 ? [w, h] : [h, w]);
      const corners = [land(t, 0, 0), land(t, cw, 0), land(t, cw, ch), land(t, 0, ch)];
      // the canvas's corners are the box's, each once
      const key = (p: [number, number]) => `${String(Math.round(p[0]))},${String(Math.round(p[1]))}`;
      expect(new Set(corners.map(key))).toEqual(
        new Set(["0,0", `${String(w)},0`, `${String(w)},${String(h)}`, `0,${String(h)}`]),
      );
      // turned clockwise: the canvas's top left corner goes to the box's top right at a quarter turn
      if (rotate === 90) expect(key(corners[0] ?? [0, 0])).toBe(`${String(w)},0`);
    }
  });
});

describe("a monochrome display's glass round its cells", () => {
  it("lies past the box on every side, turned or not; without one the canvas fills the box", () => {
    expect(placed(0, 160, 128, 0)).toBeNull();
    expect(placed(90, 160, 128, 0)).toEqual(turned(90, 160, 128));
    expect(placed(0, 252, 192, 25)).toEqual({
      position: "absolute",
      left: "-25px",
      top: "-25px",
      width: "302px",
      height: "242px",
    });
    // on its side: turned about the corner of its larger box, which starts as far before the screen's
    expect(placed(90, 192, 252, 25)).toEqual({ ...turned(90, 242, 302), left: "-25px", top: "-25px" });
  });

  it("is a tenth of the cells' width, as far as asked on each side, in its unlit colour until it is drawn", () => {
    const ground = `rgb(${GLASS.ground.join(" ")} / 1)`;
    expect(roundOf(monoFace(), 3)).toEqual({ margin: 25, shown: [25, 25, 25, 25], radius: 0, ground });
    const some = roundOf(monoFace(), 3, [12, 18, 8, 5], 4);
    expect(some).toEqual({ margin: 25, shown: [12, 18, 8, 5], radius: 4, ground });
    expect(roundOf(barFace(), 3)).toBeNull();
    if (some === null) throw new Error("no glass");
    // each side by its own length, the display's left first on the page's top as a quarter turn puts it there
    expect(roundStyle(some, 2)).toEqual({
      overflow: "visible",
      clipPath: "inset(-9px -4px -2.5px -6px round 2px)",
      backgroundColor: ground,
      boxShadow: `0 0 0 12.5px ${ground}`,
    });
    expect(roundStyle(some, 1, 90).clipPath).toBe("inset(-12px -18px -8px -5px round 4px)");
    expect(roundStyle({ ...some, radius: 0 }, 1).clipPath).toBe("inset(-18px -8px -5px -12px)");
  });

  it("is all there beneath a picture cut through, and as far as in the phone's own window over another", () => {
    expect(roundInPicture(monoFace(), 3, true)).toEqual(roundOf(monoFace(), 3));
    expect(roundInPicture(monoFace(), 3, false)).toMatchObject({ margin: 25, shown: [12, 18, 8, 5], radius: 3 });
    // a copy of the screen at a size between two scales
    expect(roundInPicture(monoFace(), 1.5, false)).toMatchObject({ margin: 13, shown: [6, 9, 4, 2] });
    expect(roundInPicture(barFace(), 3, false)).toBeNull();
  });
});

describe("a screen drawn smaller than its pixels", () => {
  it("is one laid out finer than the window's own pixel ratio, at any zoom", () => {
    expect(shownSmaller(1, 1)).toBe(false);
    expect(shownSmaller(1.25, 1.25)).toBe(false);
    expect(shownSmaller(1.5, 1.5)).toBe(false);
    // a phone too large for an 800 by 600 window even at scale 1, laid out at 1.125 to stand in it
    expect(shownSmaller(1.125, 1)).toBe(true);
    expect(shownSmaller(1.6, 1.5)).toBe(true);
  });

  it("says so: only then is a colour one drawn at its scale by the core, not enlarged by the browser", async () => {
    const h = await started();
    const said = (dpr: number) => {
      const ui = testPhoneUi();
      const setFiltered = vi.fn();
      const lcd = createElement(Lcd, { widthPx: 260, heightPx: 260, dpr, dim: 100 });
      renderIn(h, createElement(PhoneUiContext, { value: { ...ui, setFiltered } }, lcd)).unmount();
      return setFiltered.mock.calls;
    };
    expect(said(window.devicePixelRatio)).toEqual([[false]]);
    expect(said(window.devicePixelRatio * 1.125)).toEqual([[true]]);
  });
});

describe("a colour display in a picture cut through there", () => {
  it("has no black of its own behind the canvas, so a pixel its box covers in part shows the casing beneath", async () => {
    const h = await started();
    const ground = (clear: boolean) => {
      const lcd = createElement(Lcd, {
        widthPx: 260,
        heightPx: 260,
        dpr: 1.5,
        dim: 100,
        at: { left: 0, top: 0 },
        clear,
      });
      const view = renderIn(h, createElement(PhoneUiContext, { value: testPhoneUi() }, lcd));
      const box = view.container.querySelector<HTMLElement>("[data-lcd]");
      const background = box?.style.backgroundColor;
      view.unmount();
      return background;
    };
    expect(ground(true)).toBe("transparent");
    // elsewhere the box's own black stays (`.lcd`)
    expect(ground(false)).toBe("");
  });
});
