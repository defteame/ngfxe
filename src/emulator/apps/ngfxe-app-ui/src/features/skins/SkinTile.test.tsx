// SPDX-License-Identifier: MPL-2.0
// A skin's tile: its look's picture fitted by the phone's frame once its size is known (hidden until then), a monochrome
// phone's empty glass beneath it, the whole picture without a frame, a generic look's phone drawn in its colour, a
// package this version cannot use captioned.

import { fireEvent, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { SkinPackage } from "@ngfxe/core";

import { renderIn, started } from "../../test/harness";
import { SkinTile } from "./SkinTile";

/** A package of the demo's whose front picture (600 x 1400) holds its phone at 40, 60, 520 x 1280. */
const PKG: SkinPackage = {
  id: "demo-phone",
  title: "Demo Phone",
  built_in: true,
  skins: [
    { id: "grey", title: "Grey", kind: "picture", swatch: null, front: "front.svg", frame: [40, 60, 520, 1280] },
    { id: "plain", title: "Plain", kind: "picture", swatch: null, front: "front.svg" },
    { id: "silver", title: "Silver", kind: "generic", swatch: [200, 200, 200] },
    {
      id: "mono",
      title: "Mono",
      kind: "picture",
      swatch: null,
      front: "front.svg",
      frame: [40, 60, 520, 1280],
      glass: { screen: [100, 300, 400, 300], ground: [155, 167, 156] },
    },
  ],
  fits: ["AB-12"],
  findings: [],
  files: [],
  front: "front.svg",
};

/** The tile's picture, once its address has come. */
async function pictureOf(look: number) {
  const h = await started();
  const entry = PKG.skins[look];
  const { container } = renderIn(h, <SkinTile pkg={PKG} look={entry} file={entry?.front ?? null} size={148} />);
  const img = await waitFor(() => {
    const i = container.querySelector("img");
    if (!(i instanceof HTMLImageElement)) throw new Error("no picture yet");
    return i;
  });
  return { container, img };
}

describe("a skin's tile", () => {
  it("fits its look's picture by the phone's frame once its size is known, hidden until then", async () => {
    const { container, img } = await pictureOf(0);
    expect(container.firstElementChild).toHaveAttribute("data-skin-tile", "grey");
    expect(container.firstElementChild).toHaveStyle({ width: "86px", height: "148px" });
    Object.defineProperty(img, "naturalWidth", { value: 600 });
    Object.defineProperty(img, "naturalHeight", { value: 1400 });
    fireEvent.load(img);
    // the frame's height the tile's less its inset (the narrower fit): 142 / 1280
    const k = 142 / 1280;
    await waitFor(() => {
      expect(img).not.toHaveClass("invisible");
    });
    expect(parseFloat(img.style.width)).toBeCloseTo(600 * k, 3);
    expect(parseFloat(img.style.left)).toBeCloseTo((86 - 520 * k) / 2 - 40 * k, 3);
    expect(parseFloat(img.style.top)).toBeCloseTo((148 - 1280 * k) / 2 - 60 * k, 3);
  });

  it("has a monochrome phone's empty glass beneath its window, and nothing beneath a colour phone's", async () => {
    for (const [look, glass] of [
      [3, true],
      [0, false],
    ] as const) {
      const { container, img } = await pictureOf(look);
      Object.defineProperty(img, "naturalWidth", { value: 600 });
      Object.defineProperty(img, "naturalHeight", { value: 1400 });
      fireEvent.load(img);
      await waitFor(() => {
        expect(img).not.toHaveClass("invisible");
      });
      const under = [...container.querySelectorAll<HTMLElement>("[data-skin-tile] > div")];
      expect(under).toHaveLength(glass ? 1 : 0);
      if (under[0] === undefined) continue;
      expect(under[0].nextElementSibling).toBe(img);
      // the cells' box and a tenth of its width more on every side, in the glass's unlit colour
      const k = 142 / 1280;
      const { backgroundColor, width, height, top } = under[0].style;
      expect(backgroundColor).toBe("rgb(155 167 156 / 1)");
      expect(parseFloat(width)).toBeCloseTo(480 * k, 3);
      expect(parseFloat(height)).toBeCloseTo(380 * k, 3);
      expect(parseFloat(top)).toBeCloseTo((148 - 1280 * k) / 2 - 60 * k + 260 * k, 3);
    }
  });

  it("shows the whole picture where its look names no frame, or where the picture has no size of its own", async () => {
    const { img } = await pictureOf(1);
    expect(img).toHaveClass("object-contain");
    expect(img).not.toHaveClass("invisible");
    const framed = (await pictureOf(0)).img;
    Object.defineProperty(framed, "naturalWidth", { value: 0 });
    Object.defineProperty(framed, "naturalHeight", { value: 0 });
    fireEvent.load(framed);
    await waitFor(() => {
      expect(framed).toHaveClass("object-contain");
    });
    expect(framed).not.toHaveClass("invisible");
  });

  it("shows a built-in skin's small copy in a tile no larger than a card's, else the whole picture", async () => {
    const h = await started();
    const small = "https://ngfxe.test/skins/demo-phone/card/front.webp";
    vi.spyOn(h.core, "skinCard").mockReturnValue({ url: small, scale: 0.25 });
    const entry = PKG.skins[0];
    const src = async (pkg: SkinPackage, size: number) => {
      const { container } = renderIn(h, <SkinTile pkg={pkg} look={entry} file="front.svg" size={size} />);
      return waitFor(() => {
        const s = container.querySelector("img")?.getAttribute("src");
        if (s == null) throw new Error("no picture yet");
        return s;
      });
    };
    expect(await src(PKG, 148)).toBe(small);
    expect(await src(PKG, 360)).not.toBe(small);
    expect(await src({ ...PKG, built_in: false }, 148)).not.toBe(small);
  });

  it("draws the phone in a generic look's colour, and is a decoration unless it is named", async () => {
    const h = await started();
    const { container } = renderIn(h, <SkinTile pkg={PKG} look={PKG.skins[2]} file={null} size={44} />);
    const tile = container.firstElementChild;
    expect(tile).toHaveAttribute("aria-hidden", "true");
    expect(tile?.querySelector("svg rect")).toHaveStyle({ fill: "#c8c8c8" });
    const named = renderIn(h, <SkinTile pkg={PKG} look={PKG.skins[2]} file={null} size={44} label="Plain phone" />);
    expect(named.container.firstElementChild).toHaveAttribute("role", "img");
    expect(named.container.firstElementChild).toHaveAttribute("aria-label", "Plain phone");
  });

  it("stands on the phones' stage whatever it holds, and says a package this version cannot use cannot be shown", async () => {
    const h = await started();
    const drawn = renderIn(h, <SkinTile pkg={PKG} look={PKG.skins[2]} file={null} size={148} />);
    expect(drawn.container.firstElementChild).toHaveClass("thumb-stage");
    const old: SkinPackage = {
      ...PKG,
      id: "old",
      skins: [],
      findings: ["made for an older ngfxe (`ngfxe.skin/4`). This version reads `ngfxe.skin/5` only."],
    };
    const unusable = renderIn(h, <SkinTile pkg={old} look={undefined} file={null} size={148} />);
    expect(unusable.container.firstElementChild).toHaveClass("thumb-stage");
    expect(unusable.container.querySelector("[data-skin-tile-unusable]")?.textContent).toBe("Can't be shown");
    // no phone on it: the stage without its floor's shadow (`globals.css`)
    expect(unusable.container.firstElementChild).toHaveAttribute("data-tile-empty");
    // a generic look's phone, drawn: the floor under it
    expect(drawn.container.firstElementChild).not.toHaveAttribute("data-tile-empty");
    // a stage of its own only where it stands on none larger
    const bare = renderIn(h, <SkinTile pkg={PKG} look={PKG.skins[2]} file={null} size={360} bare />);
    expect(bare.container.firstElementChild).not.toHaveClass("thumb-stage");
  });
});
