// SPDX-License-Identifier: MPL-2.0
// The pen on the running phone's display that takes touch (`./PhoneUi.tsx`): what the core is told, in the display's own
// pixels, by a finger and by the mouse, and every way the pen is lifted. The pixels' own rules are
// `../../model/input/pen.test.ts`'s; the scene with a browser's touch, `test/pen.mjs`'s.

import { fireEvent, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { runningPhone } from "../../test/app";
import { shownScene } from "./stage/SceneView";

/** The demo phone of one wide display running, its view's box at the page's corner (the tests' page lays nothing out),
 *  so a point of the scene is the page's. */
async function phone(key = "phone:wide", skins: "wide" | "communicator" = "wide") {
  const h = await runningPhone(key, { mock: { tickMs: 20, skins } });
  const command = vi.spyOn(h.core, "command");
  const pressKey = vi.spyOn(h.core, "pressKey");
  const size = h.store.getState().phone?.face.displays[0];
  const place = shownScene()?.scene.items[0]?.screens[0];
  if (!size || !place) throw new Error("no display");
  /** The middle of a pixel of the display. */
  const at = (x: number, y: number) => ({
    clientX: place.box.x + ((x + 0.5) * place.box.w) / size.w,
    clientY: place.box.y + ((y + 0.5) * place.box.h) / size.h,
  });
  const stage = () => screen.getByRole("application", { name: /the phone/i });
  /** What the core was told of the pen since last asked. */
  const said = () => {
    const now = command.mock.calls.flatMap(([c]) => (c.cmd === "touch" ? [[c.x, c.y, c.down]] : []));
    command.mockClear();
    return now;
  };
  return { h, at, stage, said, pressKey };
}

type At = { clientX: number; clientY: number };
const finger = (id: number, at: At) => ({ button: 0, buttons: 1, pointerId: id, pointerType: "touch", ...at });
const mouse = (at: At, buttons = 1) => ({ button: 0, buttons, pointerId: 1, pointerType: "mouse", ...at });
const frame = () => new Promise((done) => requestAnimationFrame(done));

describe("a finger on a display that takes touch", () => {
  it("is the pen: down at its pixel, on as it moves, up where it lifts, and presses no key", async () => {
    const { at, stage, said, pressKey } = await phone();
    fireEvent.pointerDown(stage(), finger(5, at(64, 32)));
    expect(said()).toEqual([[64, 32, true]]);
    fireEvent.pointerMove(stage(), finger(5, at(100, 40)));
    fireEvent.pointerMove(stage(), finger(5, at(120, 50)));
    expect(said()).toEqual([]);
    await frame();
    expect(said()).toEqual([[120, 50, true]]);
    // off the display's left edge, among the keys there: along the edge
    fireEvent.pointerMove(stage(), finger(5, at(-60, 200)));
    await frame();
    expect(said()).toEqual([[0, 200, true]]);
    fireEvent.pointerUp(stage(), finger(5, at(576, 288)));
    fireEvent.lostPointerCapture(stage(), finger(5, at(576, 288)));
    expect(said()).toEqual([[576, 288, false]]);
    expect(pressKey).not.toHaveBeenCalled();
  });

  it("is one at a time, and a key beside the display still takes another finger", async () => {
    const { h, at, stage, said, pressKey } = await phone();
    fireEvent.pointerDown(stage(), finger(5, at(64, 32)));
    fireEvent.pointerDown(stage(), finger(6, at(300, 100)));
    fireEvent.pointerMove(stage(), finger(6, at(310, 100)));
    await frame();
    fireEvent.pointerUp(stage(), finger(6, at(310, 100)));
    expect(said()).toEqual([[64, 32, true]]);
    const names = h.store.getState().phone?.face.names ?? [];
    const key = document.querySelector('[data-phone-keys] [data-key="back"]');
    if (!key) throw new Error("no key");
    fireEvent.pointerDown(key, finger(7, { clientX: -1000, clientY: -1000 }));
    expect(pressKey).toHaveBeenLastCalledWith(names.indexOf("back"), true);
    fireEvent.pointerUp(key, finger(7, { clientX: -1000, clientY: -1000 }));
    expect(pressKey).toHaveBeenLastCalledWith(names.indexOf("back"), false);
    expect(said()).toEqual([]);
  });

  it("lifts where it is as the browser takes the finger, or the window loses the focus", async () => {
    const { at, stage, said } = await phone();
    fireEvent.pointerDown(stage(), finger(5, at(10, 20)));
    fireEvent.pointerCancel(stage(), finger(5, at(10, 20)));
    fireEvent.pointerDown(stage(), finger(6, at(30, 40)));
    fireEvent.blur(window);
    // the finger is no pen any more, wherever it goes
    fireEvent.pointerMove(stage(), finger(6, at(50, 60)));
    fireEvent.pointerUp(stage(), finger(6, at(50, 60)));
    await frame();
    expect(said()).toEqual([
      [10, 20, true],
      [10, 20, false],
      [30, 40, true],
      [30, 40, false],
    ]);
  });
});

describe("the mouse on a display that takes touch", () => {
  it("is the pen with its button down, and lifts where its button came up unseen", async () => {
    const { at, stage, said } = await phone();
    fireEvent.pointerMove(stage(), mouse(at(5, 5), 0));
    fireEvent.pointerDown(stage(), { ...mouse(at(5, 5), 2), button: 2 });
    expect(said()).toEqual([]);
    fireEvent.pointerDown(stage(), mouse(at(320, 160)));
    fireEvent.pointerMove(stage(), mouse(at(400, 160), 0));
    expect(said()).toEqual([
      [320, 160, true],
      [320, 160, false],
    ]);
  });
});

describe("a display that takes no touch", () => {
  it("tells the core nothing", async () => {
    const { at, stage, said } = await phone("phone:communicator", "communicator");
    fireEvent.pointerDown(stage(), finger(5, at(64, 32)));
    fireEvent.pointerUp(stage(), finger(5, at(64, 32)));
    expect(said()).toEqual([]);
  });
});
