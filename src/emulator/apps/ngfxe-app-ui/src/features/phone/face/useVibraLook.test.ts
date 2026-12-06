// SPDX-License-Identifier: MPL-2.0
// The vibra's look laid out on a face (`./useVibraLook.ts`'s `layOut`): the echo a strip outside each side of the body,
// or on its rim where the room outside is short; nothing beside the face.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { layOut } from "./useVibraLook";

/** A drawn face in the page: its root at `face` (client pixels, scale 1), its body's anchor at `body` (the face's own
 *  pixels) with its corners, its look's two boxes, and a key at `key` (client pixels). */
function drawnFace(face: DOMRect, body: { x: number; y: number; w: number; h: number }, key: DOMRect): HTMLElement {
  const root = document.createElement("div");
  const anchor = document.createElement("div");
  anchor.dataset.vibraLook = "";
  Object.assign(anchor.style, {
    left: `${String(body.x)}px`,
    top: `${String(body.y)}px`,
    width: `${String(body.w)}px`,
    height: `${String(body.h)}px`,
    borderRadius: "24px 24px 24px 24px",
  });
  const echo = document.createElement("div");
  echo.dataset.vibraEcho = "";
  const rim = document.createElement("div");
  rim.dataset.vibraRim = "";
  const k = document.createElement("div");
  k.dataset.key = "5";
  root.append(anchor, echo, k, rim);
  document.body.append(root);
  Object.defineProperty(root, "offsetWidth", { value: face.width });
  vi.spyOn(root, "getBoundingClientRect").mockReturnValue(face);
  vi.spyOn(k, "getBoundingClientRect").mockReturnValue(key);
  return root;
}

const rect = (x: number, y: number, w: number, h: number) => new DOMRect(x, y, w, h);

/** The page's box as the window shows it (its root's client size). */
function page(w: number, h: number): void {
  Object.defineProperty(document.documentElement, "clientWidth", { configurable: true, value: w });
  Object.defineProperty(document.documentElement, "clientHeight", { configurable: true, value: h });
}

describe("the vibra's look laid out on a drawn face", () => {
  beforeEach(() => {
    // the page clips nothing of the face (each axis as the computed style reads it)
    document.body.style.overflowX = "visible";
    document.body.style.overflowY = "visible";
  });
  afterEach(() => {
    vi.restoreAllMocks();
    document.body.replaceChildren();
    // the page's own size again (jsdom's)
    Reflect.deleteProperty(document.documentElement, "clientWidth");
    Reflect.deleteProperty(document.documentElement, "clientHeight");
  });

  it("draws the echo as a strip of each side outside the body, and nothing beside the face where room is wide", async () => {
    // the face 500 px from the window's either edge: room enough beside it for anything, and nothing is drawn there
    page(1440, 900);
    const root = drawnFace(rect(500, 50, 400, 800), { x: 10, y: 10, w: 380, h: 780 }, rect(560, 500, 280, 40));
    await layOut(root);
    const echo = root.querySelector("[data-vibra-echo]");
    const sides = [...(echo?.querySelectorAll(":scope > div") ?? [])];
    expect(sides.map((e) => [e.className, (e as HTMLElement).dataset.side])).toEqual([
      ["vibraSide", "left"],
      ["vibraSide", "right"],
    ]);
    // a strip of the body's side, never the body's width: its corner's radius and 8 px
    expect((sides[0] as HTMLElement).style.width).toBe("32px");
    expect((sides[1] as HTMLElement).style.left).toBe(`${String(10 + 380 - 32)}px`);
    expect(root.querySelector("[data-vibra-rim]")?.childElementCount).toBe(0);
    // the two strips are the whole of it: no sign beside the face (the vibrate sign's arcs are gone), nor anything else
    expect(echo?.childElementCount).toBe(2);
    expect(root.querySelector("svg")).toBeNull();
  });

  it("moves the echo onto the rim where its room outside is short", async () => {
    // the face 3 px from the window's either edge: no room for the echo's 8 px outside
    page(406, 900);
    const root = drawnFace(rect(3, 50, 400, 800), { x: 0, y: 10, w: 400, h: 780 }, rect(30, 500, 346, 40));
    await layOut(root);
    expect(root.querySelector("[data-vibra-echo]")?.childElementCount).toBe(0);
    const bands = [
      ...(root.querySelector("[data-vibra-rim]")?.querySelectorAll(":scope > div") ?? []),
    ] as HTMLElement[];
    expect(bands.map((e) => [e.className, e.dataset.side, e.dataset.ink])).toEqual([
      ["vibraRimSide", "left", "dark"],
      ["vibraRimSide", "right", "dark"],
    ]);
    // the rim's band short of the key: 27 px of rim, so the band's widest, 6 px
    expect(bands[0]?.style.getPropertyValue("--vibra-rim")).toBe("6px");
  });
});
