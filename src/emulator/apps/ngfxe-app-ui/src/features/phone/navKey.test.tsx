// SPDX-License-Identifier: MPL-2.0
// The navigation key rocked by one finger, or the mouse, on the running phone (`./PhoneUi.tsx`): what the core is given
// and in which order, the key shown down, the tick, and every way a pointer is lost. The path's own rules are
// `../../model/input/rock.test.ts`'s; the scenes with a browser's touch, `test/rock.mjs`'s.

import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { Feel } from "../../core/haptics";
import { NO_FEEL } from "../../core/haptics";
import type { DemoCore, MockOptions } from "../../core/mock";
import { runningPhone } from "../../test/app";
import { shownScene } from "./stage/SceneView";
import { shapeBox } from "../../model/skin/scene";

const DEMO = "dies/ab12-0100/r3/final.nor";
const FIVE: MockOptions = { keys: ["select"] };
const STICK: MockOptions = { keys: ["select"], nav: "stick" };

/** The demo phone running, its view's box at the page's corner (the tests' page lays nothing out), so a point of the
 *  scene is the page's. */
async function phone(mock: MockOptions = {}, feel: Feel = NO_FEEL) {
  const h = await runningPhone(DEMO, { mock: { tickMs: 20, ...mock }, feel });
  const names = h.store.getState().phone?.face.names ?? [];
  const out: string[] = [];
  const pressKey = h.core.pressKey.bind(h.core);
  vi.spyOn(h.core, "pressKey").mockImplementation((k, down) => {
    out.push(`${names[k] ?? "?"} ${down ? "down" : "up"}`);
    pressKey(k, down);
  });
  const el = (name: string) => {
    const e = document.querySelector(`[data-phone-keys] [data-key="${name}"]`);
    if (e === null) throw new Error(`no ${name}`);
    return e;
  };
  /** The middle of a key in the scene. */
  const at = (name: string) => {
    const place = shownScene()
      ?.scene.items.flatMap((i) => i.places)
      .find((p) => "key" in p && p.key === names.indexOf(name));
    if (place === undefined) throw new Error(`no ${name} in the scene`);
    const b = shapeBox(place.shape);
    return { clientX: b.x + b.w / 2, clientY: b.y + b.h / 2 };
  };
  /** The middle of the navigation key. */
  const middle = () => ({ clientX: at("up").clientX, clientY: at("left").clientY });
  const stage = () => screen.getByRole("application", { name: /the phone/i });
  /** What the core was given since last asked. */
  const said = () => out.splice(0);
  /** The keys shown down. */
  const shown = () =>
    [...document.querySelectorAll('[data-phone-keys] [data-key][aria-pressed="true"]')].map((e) =>
      e.getAttribute("data-key"),
    );
  return { h, el, at, middle, stage, said, shown };
}

type At = { clientX: number; clientY: number };
const finger = (id: number, at: At) => ({ button: 0, buttons: 1, pointerId: id, pointerType: "touch", ...at });
const mouse = (at: At, buttons = 1) => ({ button: 0, buttons, pointerId: 1, pointerType: "mouse", ...at });
const off = (at: At, x: number, y: number): At => ({ clientX: at.clientX + x, clientY: at.clientY + y });

afterEach(() => {
  vi.useRealTimers();
});

describe("a finger on the navigation key", () => {
  it("rocks it: a direction held and shown, then the next without lifting, let go at the lift", async () => {
    const { h, el, at, stage, said, shown } = await phone(FIVE);
    const c = at("select");
    fireEvent.pointerDown(el("select"), finger(5, c));
    expect(said()).toEqual([]);
    fireEvent.pointerMove(stage(), finger(5, off(c, 0, -14)));
    expect(said()).toEqual(["up down"]);
    expect(shown()).toEqual(["up"]);
    // straight on to the right, far off the key: up lets go first
    fireEvent.pointerMove(stage(), finger(5, off(c, 200, 20)));
    expect(said()).toEqual(["up up", "right down"]);
    expect(shown()).toEqual(["right"]);
    // the machine may have the last direction down for a while yet: it isn't drawn so
    const names = h.store.getState().phone?.face.names ?? [];
    act(() => {
      const now = h.store.getState().phone;
      if (now === null) throw new Error("no phone");
      const both = 2 ** names.indexOf("up") + 2 ** names.indexOf("right");
      h.store.setState({ phone: { ...now, status: { ...now.status, keys_down: both } } });
    });
    expect(shown()).toEqual(["right"]);
    // back in the middle nothing is held, and lifting there presses nothing
    fireEvent.pointerMove(stage(), finger(5, off(c, 1, 1)));
    expect(said()).toEqual(["right up"]);
    fireEvent.pointerUp(stage(), finger(5, off(c, 1, 1)));
    fireEvent.lostPointerCapture(stage(), finger(5, c));
    expect(said()).toEqual([]);
    expect(shown()).toEqual([]);
  });

  it("presses a direction it comes down on at once, and slides straight to the opposite one", async () => {
    const { el, at, stage, said } = await phone(FIVE);
    const c = at("up");
    fireEvent.pointerDown(el("up"), finger(5, c));
    expect(said()).toEqual(["up down"]);
    for (let y = 2; y <= 60; y += 2) fireEvent.pointerMove(stage(), finger(5, off(c, 0, y)));
    expect(said()).toEqual(["up up", "down down"]);
    fireEvent.pointerUp(stage(), finger(5, off(c, 0, 60)));
    expect(said()).toEqual(["down up"]);
  });

  it("presses the middle key as it lifts, shown down a moment, or holds it where it stays", async () => {
    const { el, at, stage, said, shown } = await phone(FIVE);
    vi.useFakeTimers();
    const c = at("select");
    fireEvent.pointerDown(el("select"), finger(5, c));
    fireEvent.pointerUp(stage(), finger(5, c));
    expect(said()).toEqual(["select down", "select up"]);
    expect(shown()).toContain("select");
    act(() => {
      vi.advanceTimersByTime(399);
    });
    fireEvent.pointerDown(el("select"), finger(6, c));
    act(() => {
      vi.advanceTimersByTime(399);
    });
    expect(said()).toEqual([]);
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(said()).toEqual(["select down"]);
    fireEvent.pointerUp(stage(), finger(6, c));
    expect(said()).toEqual(["select up"]);
  });

  it("presses nothing in the middle of a key that has no middle key, and rocks from there", async () => {
    const { middle, stage, said } = await phone();
    const c = middle();
    fireEvent.pointerDown(stage(), finger(5, c));
    fireEvent.pointerUp(stage(), finger(5, c));
    expect(said()).toEqual([]);
    fireEvent.pointerDown(stage(), finger(6, c));
    fireEvent.pointerMove(stage(), finger(6, off(c, -13, 0)));
    fireEvent.pointerUp(stage(), finger(6, off(c, -13, 0)));
    expect(said()).toEqual(["left down", "left up"]);
  });

  it("waits beside a small stick's middle, the mouse doesn't", async () => {
    const { el, at, stage, said } = await phone(STICK);
    const s = at("select");
    // on the direction, a little beside the middle: the edge of `up` nearest it
    const c = off(s, 0, -15);
    fireEvent.pointerDown(el("up"), finger(5, c));
    expect(said()).toEqual([]);
    fireEvent.pointerMove(stage(), finger(5, off(c, 0, 13)));
    expect(said()).toEqual(["down down"]);
    fireEvent.pointerUp(stage(), finger(5, off(c, 0, 13)));
    fireEvent.pointerDown(el("up"), finger(6, c));
    fireEvent.pointerUp(stage(), finger(6, c));
    expect(said()).toEqual(["down up", "up down", "up up"]);
    fireEvent.pointerDown(el("up"), mouse(c));
    expect(said()).toEqual(["up down"]);
    fireEvent.pointerUp(el("up"), mouse(c, 0));
    expect(said()).toEqual(["up up"]);
  });

  it("ticks at each new direction and at a tap, not as it lets go", async () => {
    const { h, el, at, stage } = await phone(FIVE, { tick: "vibrate", vibra: true });
    const ticks = () => h.deps.haptics.calls.filter((c) => c === "tick").length;
    const c = at("select");
    fireEvent.pointerDown(el("select"), finger(5, c));
    expect(ticks()).toBe(0);
    fireEvent.pointerMove(stage(), finger(5, off(c, 20, 0)));
    expect(ticks()).toBe(1);
    fireEvent.pointerMove(stage(), finger(5, off(c, 0, 20)));
    expect(ticks()).toBe(2);
    fireEvent.pointerMove(stage(), finger(5, c));
    fireEvent.pointerUp(stage(), finger(5, c));
    expect(ticks()).toBe(2);
    fireEvent.pointerDown(el("select"), finger(6, c));
    fireEvent.pointerUp(stage(), finger(6, c));
    expect(ticks()).toBe(3);
    // the mouse ticks nothing
    fireEvent.pointerDown(el("up"), mouse(at("up")));
    fireEvent.pointerUp(el("up"), mouse(at("up"), 0));
    expect(ticks()).toBe(3);
  });
});

describe("no key stays down", () => {
  /** A finger that holds `right` from the middle. */
  async function rocking() {
    const p = await phone(FIVE);
    const c = p.at("select");
    fireEvent.pointerDown(p.el("select"), finger(5, c));
    fireEvent.pointerMove(p.stage(), finger(5, off(c, 30, 0)));
    expect(p.said()).toEqual(["right down"]);
    /** The finger, still down, moves on and lifts: nothing more comes of it. */
    const over = () => {
      expect(p.shown()).toEqual([]);
      fireEvent.pointerMove(p.stage(), finger(5, off(c, 0, 30)));
      fireEvent.pointerUp(p.stage(), finger(5, off(c, 0, 30)));
      expect(p.said()).toEqual([]);
      // and the next finger rocks it again
      fireEvent.pointerDown(p.el("select"), finger(9, c));
      fireEvent.pointerMove(p.stage(), finger(9, off(c, 0, 30)));
      fireEvent.pointerUp(p.stage(), finger(9, off(c, 0, 30)));
      expect(p.said()).toEqual(["down down", "down up"]);
    };
    return { ...p, c, over };
  }

  /** The phone opens its camera, whose permission the browser has `kept`, and `getUserMedia` never answers: what the
   *  core was given before it was called, and whether the keyboard's keys were let go of too. */
  async function asksForCamera({ h, said }: Awaited<ReturnType<typeof rocking>>, kept: PermissionState) {
    const lost = vi.spyOn(h.core, "focusLost");
    let given: { said: string[]; keyboard: number } | null = null;
    h.deps.media = {
      devices: () => Promise.resolve([]),
      open: () => {
        given = { said: said(), keyboard: lost.mock.calls.length };
        return new Promise(() => undefined);
      },
      permission: () => Promise.resolve(kept),
    };
    act(() => {
      (h.core as DemoCore).useMedia("camera", true);
    });
    await act(() =>
      vi.waitFor(() => {
        expect(given).not.toBeNull();
      }),
    );
    return given;
  }

  it("where the browser takes the pointer (a scroll, the edge's swipe)", async () => {
    const { stage, said, c, over } = await rocking();
    fireEvent.pointerCancel(stage(), finger(5, c));
    expect(said()).toEqual(["right up"]);
    over();
  });

  it("where the capture is lost", async () => {
    const { stage, said, c, over } = await rocking();
    fireEvent.lostPointerCapture(stage(), finger(5, c));
    expect(said()).toEqual(["right up"]);
    over();
  });

  it("where the window loses the focus", async () => {
    const { said, over } = await rocking();
    act(() => {
      window.dispatchEvent(new Event("blur"));
    });
    expect(said()).toEqual(["right up"]);
    over();
  });

  it("where the window loses the focus, any key: not shown down until a lift that may never come", async () => {
    const { el, at, stage, said, shown } = await phone(FIVE);
    fireEvent.pointerDown(el("5"), finger(5, at("5")));
    expect(shown()).toEqual(["5"]);
    act(() => {
      window.dispatchEvent(new Event("blur"));
    });
    expect(shown()).toEqual([]);
    fireEvent.pointerUp(stage(), finger(5, at("5")));
    expect(said()).toEqual(["5 down", "5 up"]);
  });

  it("where the page is hidden", async () => {
    const { said, over } = await rocking();
    const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    act(() => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    hidden.mockRestore();
    expect(said()).toEqual(["right up"]);
    over();
  });

  it("where the browser is about to ask for the camera: the lift may go to its question", async () => {
    const p = await rocking();
    fireEvent.pointerDown(p.el("5"), finger(6, p.at("5")));
    fireEvent.pointerDown(p.el("7"), mouse(p.at("7")));
    expect(p.said()).toEqual(["5 down", "7 down"]);
    const given = await asksForCamera(p, "prompt");
    expect(given).toEqual({ said: ["right up", "5 up", "7 up"], keyboard: 1 });
    p.over();
  });

  it("but with the browser's answer kept it asks nothing, and a held key stays until the lift", async () => {
    for (const kept of ["granted", "denied"] as const) {
      const p = await rocking();
      expect(await asksForCamera(p, kept)).toEqual({ said: [], keyboard: 0 });
      expect(p.shown()).toEqual(["right"]);
      fireEvent.pointerUp(p.stage(), finger(5, off(p.c, 30, 0)));
      expect(p.said()).toEqual(["right up"]);
      cleanup();
    }
  });

  it("where a second finger off the keys begins a pinch", async () => {
    const { stage, said, shown, c } = await rocking();
    const ground = document.querySelector("[data-phone-scroll]");
    if (ground === null) throw new Error("no ground");
    fireEvent.pointerDown(ground, finger(6, { clientX: -900, clientY: -900 }));
    expect(said()).toEqual(["right up"]);
    fireEvent.pointerMove(stage(), finger(5, off(c, 0, 30)));
    expect(said()).toEqual([]);
    expect(shown()).toEqual([]);
    for (const id of [5, 6]) fireEvent.pointerUp(ground, finger(id, c));
    expect(said()).toEqual([]);
  });

  it("where the phone's view goes while a finger holds, or waits", async () => {
    const held = await rocking();
    cleanup();
    expect(held.said()).toEqual(["right up"]);
    const p = await phone(FIVE);
    fireEvent.pointerDown(p.el("select"), finger(5, p.at("select")));
    vi.useFakeTimers();
    cleanup();
    vi.advanceTimersByTime(1000);
    expect(p.said()).toEqual([]);
  });

  it("where a mouse's button came up unseen", async () => {
    const { el, at, said } = await phone(FIVE);
    const c = at("select");
    fireEvent.pointerDown(el("select"), mouse(c));
    fireEvent.pointerMove(el("select"), mouse(off(c, 20, 0)));
    expect(said()).toEqual(["right down"]);
    fireEvent.pointerMove(el("select"), mouse(off(c, 40, 0), 0));
    expect(said()).toEqual(["right up"]);
    fireEvent.pointerMove(el("select"), mouse(off(c, 0, 40), 0));
    expect(said()).toEqual([]);
  });

  it("where a finger's lift never came: the next one starts afresh", async () => {
    const { el, stage, said, c } = await rocking();
    fireEvent.pointerDown(el("select"), { ...finger(7, c), isPrimary: true });
    expect(said()).toEqual(["right up"]);
    fireEvent.pointerMove(stage(), finger(7, off(c, 0, 30)));
    fireEvent.pointerUp(stage(), finger(7, off(c, 0, 30)));
    expect(said()).toEqual(["down down", "down up"]);
  });
});

describe("beside other pointers and keys", () => {
  it("ignores a second finger on the key, and lets one on another key press it", async () => {
    const { el, at, stage, said } = await phone(FIVE);
    const c = at("select");
    fireEvent.pointerDown(el("select"), finger(5, c));
    fireEvent.pointerMove(stage(), finger(5, off(c, 30, 0)));
    fireEvent.pointerDown(el("left"), finger(6, at("left")));
    fireEvent.pointerMove(stage(), finger(6, off(at("left"), 0, 40)));
    expect(said()).toEqual(["right down"]);
    fireEvent.pointerDown(el("5"), finger(7, at("5")));
    expect(said()).toEqual(["5 down"]);
    fireEvent.pointerUp(stage(), finger(6, at("left")));
    expect(said()).toEqual([]);
    fireEvent.pointerUp(stage(), finger(5, off(c, 30, 0)));
    fireEvent.pointerUp(stage(), finger(7, at("5")));
    expect(said()).toEqual(["right up", "5 up"]);
  });

  it("takes the mouse the same way, from a direction and from the middle", async () => {
    const { el, at, said, shown } = await phone(FIVE);
    const c = at("left");
    fireEvent.pointerDown(el("left"), mouse(c));
    expect(said()).toEqual(["left down"]);
    fireEvent.pointerMove(el("left"), mouse(off(c, 60, 0)));
    expect(said()).toEqual(["left up", "right down"]);
    expect(shown()).toEqual(["right"]);
    fireEvent.pointerUp(el("left"), mouse(off(c, 60, 0), 0));
    expect(said()).toEqual(["right up"]);
    fireEvent.pointerDown(el("select"), mouse(at("select")));
    fireEvent.pointerUp(el("select"), mouse(at("select"), 0));
    expect(said()).toEqual(["select down", "select up"]);
  });

  it("leaves the keyboard and a screen reader their keys", async () => {
    const { h, el } = await phone(FIVE);
    const cmd = vi.spyOn(h.core, "command");
    fireEvent.click(el("select"), { detail: 0 });
    fireEvent.click(el("up"), { detail: 0 });
    const names = h.store.getState().phone?.face.names ?? [];
    expect(cmd.mock.calls.map(([c]) => c)).toEqual([
      { cmd: "hold", key: names.indexOf("select"), ms: 150 },
      { cmd: "hold", key: names.indexOf("up"), ms: 150 },
    ]);
  });

  it("switched off, every key is a key again: pressed at once, held wherever the pointer goes", async () => {
    const { h, el, at, stage, said } = await phone(FIVE);
    act(() => {
      h.store.getState().setNavSlide(false);
    });
    expect(h.deps.stored.get("ngfxe.nav.slide")).toBe("off");
    const c = at("select");
    fireEvent.pointerDown(el("select"), finger(5, c));
    fireEvent.pointerMove(stage(), finger(5, off(c, 40, 0)));
    expect(said()).toEqual(["select down"]);
    fireEvent.pointerUp(stage(), finger(5, off(c, 40, 0)));
    fireEvent.pointerDown(el("select"), mouse(c));
    fireEvent.pointerMove(el("select"), mouse(off(c, 40, 0)));
    fireEvent.pointerUp(el("select"), mouse(off(c, 40, 0), 0));
    expect(said()).toEqual(["select up", "select down", "select up"]);
  });
});
