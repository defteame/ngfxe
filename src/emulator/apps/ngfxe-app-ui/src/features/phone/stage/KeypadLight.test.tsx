// SPDX-License-Identifier: MPL-2.0
// The keypad's light on a phone's picture: one layer, the keymat's box, clipped to the outlines of the keys it lights
// (all but the edge keys and the plugs), dark until a report lights the face's keypad light; nothing for a view that
// outlines no such key.

import { act, render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { DEMO_LIGHTS } from "../../../core/mockLights";
import { faceOutline, outlineOf } from "../../../core/mockOutlines";
import type { Face, SkinView } from "../../../core/types";
import { barFace } from "../../../test/skins";
import { LightsHub, shown } from "../../../model/lights/lights";
import { KEYPAD_LIFT, KEYPAD_WARM_WHITE, KeypadLight, keypadKeys, seamOf } from "./KeypadLight";

const NAMES = ["1", "select", "power", "volup", "charger", "end", "ptt"];

function view(keys: number[]): SkinView {
  return {
    id: "front",
    side: "front",
    poses: [],
    title: "Front",
    credit: "",
    file: "f.webp",
    sha256: "",
    bytes: 0,
    format: "webp",
    size: [600, 1400],
    frame: [0, 0, 600, 1400],
    scale: null,
    screens: [],
    keys: keys.map((key) =>
      key === 5
        ? {
            key,
            outline: faceOutline([
              { at: [100, 900], out: [20, -20] },
              { at: [200, 900], in: [-20, -20] },
              [200, 960],
              [100, 960],
            ]),
          }
        : { key, outline: outlineOf({ rect: [100 + 40 * key, 1000, 30, 30] }) },
    ),
    moves: [],
  };
}

const face: Face = { ...barFace(128, 128, [], NAMES), lights: DEMO_LIGHTS };
const keypad = DEMO_LIGHTS.findIndex((l) => l.id === "keypad");

describe("the keypad's light on a picture", () => {
  it("lights the keys of the keymat: not the edges' keys (power, volume, push-to-talk), not a plug", () => {
    expect(keypadKeys(face, view([0, 1, 2, 3, 4, 5, 6])).map((k) => k.key)).toEqual([0, 1, 5]);
    // a power key its phone has on the front is of the keymat, and so are the Menu, Edit and C keys
    const names = ["menu", "power", "edit", "clear", "volup"];
    const front = { on: "beside", side: "right", half: "upper" } as const;
    const own: Face = { ...barFace(128, 128, [], names), places: [null, front, null, null, null] };
    expect(keypadKeys(own, view([0, 1, 2, 3, 4])).map((k) => k.key)).toEqual([0, 1, 2, 3]);
    // the seam's stroke: 6 picture pixels on a picture 1,240 long, in proportion on a larger one
    expect(seamOf({ ...view([]), size: [874, 1240] })).toBe(6);
    expect(seamOf({ ...view([]), size: [3543, 2669] })).toBe(17.1);
  });

  it("is dark until the keypad light is on, then as bright as its LEDs' light, a warm white lifting the keys", () => {
    const hub = new LightsHub();
    hub.open(DEMO_LIGHTS);
    const { container } = render(
      <KeypadLight face={face} view={view([0, 1, 2, 5])} hub={hub} src={[0, 0, 600, 1400]} width={300} height={700} />,
    );
    const layer = container.querySelector<SVGSVGElement>('svg[data-light="keypad"]');
    expect(layer?.style.opacity).toBe("0.000");
    // the mask: the three keys it lights, the curved one by its path, each stroked to close a key's seams
    expect(layer?.querySelectorAll("mask g > *")).toHaveLength(3);
    expect([...(layer?.querySelectorAll("mask path") ?? [])].map((p) => p.getAttribute("d"))).toContainEqual(
      expect.stringContaining("C 120 880"),
    );
    expect(layer?.querySelector("mask g")?.getAttribute("stroke-width")).toBe("6.8");
    // its layer the keymat's box (the keys and half their stroke), not the picture's: 110 x 155 of 600 x 1400 picture
    // pixels, at half a CSS pixel each
    expect(layer?.getAttribute("viewBox")).toBe("95 880 110 155");
    expect([layer?.getAttribute("width"), layer?.getAttribute("height")]).toEqual(["55", "77.5"]);
    expect([layer?.style.left, layer?.style.top]).toEqual(["47.5px", "440px"]);
    const levels = DEMO_LIGHTS.map(() => ({ now: 0, peak: 0, mean: 0 }));
    levels[keypad] = { now: 50, peak: 50, mean: 50 };
    act(() => {
      hub.publish({ levels });
    });
    expect(layer?.style.opacity).toBe(shown(0.5).toFixed(3));
    expect(layer?.style.fill).toBe(`rgb(${KEYPAD_WARM_WHITE.map((c) => Math.round(c * KEYPAD_LIFT)).join(" ")})`);
  });

  it("takes the face's colour for its keypad light where the records give one", () => {
    const blue: Face = {
      ...face,
      lights: DEMO_LIGHTS.map((l) => (l.id === "keypad" ? { ...l, rgb: [80, 160, 255] } : l)),
    };
    const hub = new LightsHub();
    hub.open(blue.lights);
    const { container } = render(
      <KeypadLight face={blue} view={view([0])} hub={hub} src={[0, 0, 600, 1400]} width={300} height={700} />,
    );
    const levels = blue.lights.map(() => ({ now: 0, peak: 0, mean: 0 }));
    levels[keypad] = { now: 100, peak: 100, mean: 100 };
    act(() => {
      hub.publish({ levels });
    });
    const layer = container.querySelector<SVGSVGElement>('svg[data-light="keypad"]');
    expect(layer?.style.fill).toBe("rgb(10 19 31)");
    expect(layer?.style.opacity).toBe("1.000");
  });

  it("is nothing where the view outlines no key it lights, or the face has no keypad light", () => {
    const hub = new LightsHub();
    const none = render(
      <KeypadLight face={face} view={view([2, 3])} hub={hub} src={[0, 0, 600, 1400]} width={300} height={700} />,
    );
    expect(none.container.querySelectorAll("svg")).toHaveLength(0);
    const dark = render(
      <KeypadLight
        face={{ ...face, lights: [] }}
        view={view([0, 1])}
        hub={hub}
        src={[0, 0, 600, 1400]}
        width={300}
        height={700}
      />,
    );
    expect(dark.container.querySelectorAll("svg")).toHaveLength(0);
  });
});
