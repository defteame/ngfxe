// SPDX-License-Identifier: MPL-2.0
// A view's lights and the drawn phone's edge bars: a light the face names is its own canvas (the box its blur reaches),
// dark until a report lights it; a place naming no light of the face's is not drawn; the drawn phone has a bar for each
// signalling group on its edges.

import { act, render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { DEMO_LIGHTS, PLAIN_LIGHTS } from "../../../core/mockLights";
import { outlineOf } from "../../../core/mockOutlines";
import type { Face, SkinView } from "../../../core/types";
import { barFace } from "../../../test/skins";
import { LightsHub } from "../../../model/lights/lights";
import { ViewLights } from "./ViewLights";
import { EdgeLights } from "./EdgeLights";
import { edgeGroups } from "../../../model/lights/places";

function view(): SkinView {
  const strip = (light: string, x: number) => ({
    light,
    outline: outlineOf({ rect: [x, 100, 20, 300] }),
    glow: 16,
  });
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
    keys: [],
    moves: [],
    lights: [strip("side.upper-left", 10), strip("torch", 560)],
  };
}

const face: Face = { ...barFace(), lights: DEMO_LIGHTS };

/** The next animation frame. */
const frame = () => new Promise<void>((ok) => requestAnimationFrame(() => ok()));

describe("a view's lights", () => {
  it("are dark until a report lights them, at its peak for a frame, then at its level, in their members' mix", async () => {
    const hub = new LightsHub();
    hub.open(DEMO_LIGHTS);
    const { container } = render(
      <ViewLights face={face} view={view()} hub={hub} layer="glow" src={[0, 0, 600, 1400]} width={300} height={700} />,
    );
    // the place naming a light the face has not is not drawn
    const places = [...container.querySelectorAll<HTMLCanvasElement>("canvas[data-light]")];
    expect(places.map((p) => p.dataset.light)).toEqual(["side.upper-left"]);
    expect(places.map((p) => p.style.opacity)).toEqual(["0.000"]);
    // its canvas the box its blur reaches (the strip 20 x 300 at 10, 100, its deviation 8 four times more on every
    // side: 84 x 364), not the picture's, at half a CSS pixel a picture pixel; its backing four pixels a deviation (half
    // a picture pixel), whatever the device
    const [one] = places;
    expect([one?.style.left, one?.style.top, one?.style.width, one?.style.height]).toEqual([
      "-11px",
      "34px",
      "42px",
      "182px",
    ]);
    expect([one?.width, one?.height]).toEqual([42, 182]);
    const levels = DEMO_LIGHTS.map(() => ({ now: 0, peak: 0, mean: 0 }));
    const red = DEMO_LIGHTS.findIndex((l) => l.id === "side.upper-left.red");
    levels[red] = { now: 40, peak: 100, mean: 30 };
    act(() => {
      hub.publish({ levels });
    });
    // the peak, in the red's colour: the place's light alone says how it glows
    expect(places[0]?.style.opacity).toBe("1.000");
    expect(places[0]?.dataset.colour).toBe("rgb(255 0 0)");
    // and the place itself, lit: its outline in that colour, opaque, at the same level, over the strip's own box
    const core = container.querySelector<SVGSVGElement>("svg[data-light-core]");
    expect(core?.dataset.lightCore).toBe("side.upper-left");
    expect([core?.style.left, core?.style.top, core?.style.width, core?.style.height]).toEqual([
      "5px",
      "50px",
      "10px",
      "150px",
    ]);
    expect([core?.style.opacity, core?.dataset.colour]).toEqual(["1.000", "rgb(255 0 0)"]);
    await act(frame);
    // then its level now, 40 % of the duty, as a glow shows it (the light it gives 40 % of the full)
    expect(places[0]?.style.opacity).toBe("0.667");
    expect(core?.style.opacity).toBe("0.667");
  });

  it("are nothing on a view that places none", () => {
    const hub = new LightsHub();
    const { container } = render(
      <ViewLights
        face={face}
        view={{ ...view(), lights: [] }}
        hub={hub}
        layer="bloom"
        src={[0, 0, 600, 1400]}
        width={300}
        height={700}
      />,
    );
    expect(container.querySelectorAll("canvas")).toHaveLength(0);
  });
});

describe("the drawn phone's edge lights", () => {
  it("are a bar a signalling group on its edge, none for a phone without", () => {
    expect(edgeGroups(face).map((g) => [g.light, g.edge, g.from, g.to])).toEqual([
      ["side.upper-left", "left", 12, 42],
      ["side.upper-right", "right", 12, 42],
      ["side.lower-left", "left", 58, 88],
      ["side.lower-right", "right", 58, 88],
    ]);
    const hub = new LightsHub();
    hub.open(DEMO_LIGHTS);
    const { container } = render(<EdgeLights face={face} hub={hub} />);
    expect(container.querySelectorAll("[data-edge]")).toHaveLength(4);
    const plain = render(<EdgeLights face={{ ...face, lights: PLAIN_LIGHTS }} hub={hub} />);
    expect(plain.container.querySelectorAll("[data-edge]")).toHaveLength(0);
  });
});
