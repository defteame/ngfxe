// SPDX-License-Identifier: MPL-2.0
// A light that brings a picture of the phone lit: its picture is loaded and lies over the view's at the light's level,
// and the light takes no part in what glows; a view without such a light is the same object as before; one whose picture
// cannot load glows like any other.

import { act, render, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { DEMO_LIGHTS } from "../../../core/mockLights";
import { outlineOf } from "../../../core/mockOutlines";
import type { Core, Face, Skin, SkinLight, SkinView } from "../../../core/types";
import { LightsHub, shown } from "../../../model/lights/lights";
import { barFace, photoSkin } from "../../../test/skins";
import { LitPictures, litKeypad, useLitLights, type LitLight } from "./LitPictures";

const face: Face = { ...barFace(), lights: DEMO_LIGHTS };
const AT = { left: "0px", top: "0px", width: "300px", height: "600px" };

const light = (name: string, file?: string): SkinLight => ({
  light: name,
  outline: outlineOf({ rect: [10, 10, 20, 20] }),
  glow: 8,
  ...(file === undefined ? {} : { lit: { file, sha256: file, format: "webp" } }),
});

/** A picture look whose front places `lights`, and that view. */
function skinOf(lights: SkinLight[]): { skin: Skin; view: SkinView } {
  const skin = photoSkin([600, 1200], [0, 0, 600, 1200], [100, 100, 200, 200]);
  const [front] = skin.views;
  if (front === undefined) throw new Error("no front");
  const view = { ...front, lights };
  return { skin: { ...skin, views: [view] }, view };
}

/** A core that gives each picture's address by its file, or none where `lost` has it. */
function coreWith(lost: readonly string[] = []) {
  const skinUrl = vi.fn((_: Skin, p: { file: string }) =>
    Promise.resolve(lost.includes(p.file) ? null : `https://example.org/${p.file}`),
  );
  return { core: { skinUrl } as unknown as Core, skinUrl };
}

describe("a view's lights that bring a picture", () => {
  it("are told apart from those that glow, each with its picture once loaded", async () => {
    const { skin, view } = skinOf([light("keypad", "lit.webp"), light("side.upper-left")]);
    const { core, skinUrl } = coreWith();
    const { result } = renderHook(() => useLitLights(core, skin, view));
    // until the picture is in, the light does not show, and does not glow in its place
    expect(result.current.lit).toEqual([{ light: "keypad", url: null }]);
    expect(result.current.rest?.lights?.map((l) => l.light)).toEqual(["side.upper-left"]);
    await waitFor(() => {
      expect(result.current.lit).toEqual([{ light: "keypad", url: "https://example.org/lit.webp" }]);
    });
    expect(skinUrl).toHaveBeenCalledTimes(1);
    expect(result.current.rest?.keys).toBe(view.keys);
  });

  it("leave a view with none of them as it is, asking for nothing", () => {
    const { skin, view } = skinOf([light("side.upper-left")]);
    const { core, skinUrl } = coreWith();
    const { result } = renderHook(() => useLitLights(core, skin, view));
    expect(result.current.lit).toEqual([]);
    expect(result.current.rest).toBe(view);
    expect(skinUrl).not.toHaveBeenCalled();
  });

  it("glow like any other where their picture cannot load", async () => {
    const { skin, view } = skinOf([light("keypad", "gone.webp")]);
    const { core } = coreWith(["gone.webp"]);
    const { result } = renderHook(() => useLitLights(core, skin, view));
    await waitFor(() => {
      expect(result.current.lit).toEqual([]);
    });
    expect(result.current.rest).toBe(view);
  });
});

describe("a light's picture", () => {
  const keypad = DEMO_LIGHTS.findIndex((l) => l.id === "keypad");
  const lit: LitLight[] = [
    { light: "keypad", url: "https://example.org/lit.webp" },
    { light: "side.upper-left", url: null },
    { light: "torch", url: "https://example.org/torch.webp" },
  ];

  it("lies over the view's at the light's level; one not loaded yet, or of a light the face lacks, is not drawn", () => {
    const hub = new LightsHub();
    hub.open(DEMO_LIGHTS);
    const { container } = render(<LitPictures face={face} lit={lit} hub={hub} at={AT} />);
    const pictures = [...container.querySelectorAll<HTMLImageElement>("img")];
    expect(pictures.map((p) => [p.dataset.lit, p.getAttribute("src")])).toEqual([
      ["keypad", "https://example.org/lit.webp"],
    ]);
    const [one] = pictures;
    expect(one?.style.opacity).toBe("0.000");
    expect([one?.style.left, one?.style.top, one?.style.width, one?.style.height]).toEqual(Object.values(AT));
    // what it shows is the keys' light: nothing for a screen reader to name
    expect([one?.alt, one?.getAttribute("aria-hidden")]).toEqual(["", "true"]);
    const levels = DEMO_LIGHTS.map(() => ({ now: 0, peak: 0, mean: 0 }));
    levels[keypad] = { now: 50, peak: 50, mean: 50 };
    act(() => {
      hub.publish({ levels });
    });
    expect(one?.style.opacity).toBe(shown(0.5).toFixed(3));
  });

  it("is the keypad's light where it names it, alone or by its group", () => {
    expect(litKeypad(face, lit)).toBe(true);
    expect(litKeypad(face, lit.slice(1))).toBe(false);
    // a phone without a keypad light
    expect(litKeypad({ ...face, lights: [] }, lit)).toBe(false);
  });
});
