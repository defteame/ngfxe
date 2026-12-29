// SPDX-License-Identifier: MPL-2.0
// The lid taken at its edge: a press and a pull open and close the phone, once each, the keyboard stays with the lid,
// and the handle has its name beside it until the lid was used that way once.

import { act, fireEvent } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { USED_KEY } from "../../../store/ui";
import { runningPhone } from "../../../test/app";
import type { Harness } from "../../../test/harness";

const MOCK = { tickMs: 20, skins: "poses" } as const;
const clamshell = () => runningPhone("dies/ef56-0100/r1/final.nor", { mock: MOCK });

const edge = (): HTMLButtonElement => {
  const el = document.querySelector<HTMLButtonElement>("[data-lid-edge] button");
  if (el === null) throw new Error("no edge");
  return el;
};
const told = () => document.querySelector("[data-lid-told]")?.textContent ?? null;
const pose = (h: Harness) => h.store.getState().phone?.pose ?? 0;
const point = (type: string, x: number, more: PointerEventInit = {}) => {
  fireEvent(
    edge(),
    new PointerEvent(type, {
      bubbles: true,
      cancelable: true,
      pointerId: 1,
      button: 0,
      clientX: x,
      clientY: 0,
      ...more,
    }),
  );
};
const press = () => {
  point("pointerdown", 100);
  point("pointerup", 100);
  fireEvent.click(edge(), { detail: 1 });
};

describe("the edge of a phone's lid", () => {
  it("opens the phone with a press and closes it with another, named for what it does", async () => {
    const h = await clamshell();
    expect(edge()).toHaveAccessibleName("Open lid");
    press();
    expect(pose(h)).toBe(1);
    expect(edge()).toHaveAccessibleName("Close lid");
    press();
    expect(pose(h)).toBe(0);
  });

  it("leaves the phone open for a second press that began before the page showed it so", async () => {
    const h = await clamshell();
    point("pointerdown", 100);
    act(() => {
      h.store.getState().setPose(1);
    });
    point("pointerup", 100);
    fireEvent.click(edge(), { detail: 2 });
    expect(pose(h)).toBe(1);
  });

  it("opens it with a pull of more than a slip, and the click at the pull's end is no press", async () => {
    const h = await clamshell();
    point("pointerdown", 100);
    point("pointermove", 110);
    expect(pose(h)).toBe(0);
    point("pointermove", 120);
    expect(pose(h)).toBe(1);
    point("pointermove", 160);
    point("pointerup", 160);
    fireEvent.click(edge(), { detail: 1 });
    expect(pose(h)).toBe(1);
  });

  it("keeps the keyboard: Enter opens and Enter closes", async () => {
    const h = await clamshell();
    act(() => {
      edge().focus();
    });
    for (const to of [1, 0]) {
      // a button's click by a key
      fireEvent.click(edge(), { detail: 0 });
      expect(pose(h)).toBe(to);
      expect(edge()).toHaveFocus();
    }
  });

  it("answers at its handle alone while a tap anywhere is to give the sound, and a moment after", async () => {
    const h = await clamshell();
    const size = () => [edge().style.width, edge().style.height];
    const whole = size();
    vi.useFakeTimers();
    try {
      act(() => {
        h.store.setState({ soundHeld: true });
      });
      // the handle, 40 px long with a finger's 10 beyond both ends, and its words beside it
      const sign = size();
      expect(sign).toEqual(["114px", "44px"]);
      act(() => {
        h.store.setState({ soundHeld: false });
      });
      // the click of the tap that gave the sound comes now
      expect(size()).toEqual(sign);
      act(() => {
        vi.advanceTimersByTime(700);
      });
      expect(size()).toEqual(whole);
      expect(whole).not.toEqual(sign);
      act(() => {
        h.store.getState().setPose(1);
        h.store.getState().setPose(0);
      });
      expect(told()).toBeNull();
      act(() => {
        h.store.setState({ soundHeld: true });
      });
      expect(size()).toEqual(["60px", "44px"]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("has its name beside it until the phone was opened once, then until it was closed once, by whatever way", async () => {
    const h = await clamshell();
    expect(told()).toBe("Open lid");
    act(() => {
      h.store.getState().setPose(1);
    });
    expect(told()).toBe("Close lid");
    act(() => {
      h.store.getState().setPose(0);
    });
    expect(told()).toBeNull();
    expect(JSON.parse(h.deps.stored.get(USED_KEY) ?? "{}")).toEqual({ opened: true, closed: true });
  });
});

describe("a lid with an edge on the closed phone alone", () => {
  it("gives the keyboard to the bar's Lid as it opens", async () => {
    const h = await clamshell();
    act(() => {
      const { phone } = h.store.getState();
      if (!phone) throw new Error("no phone runs");
      const skins = phone.face.skins.map((s) => ({
        ...s,
        views: s.views.map((v) => (v.poses.includes(1) ? { ...v, moves: [] } : v)),
      }));
      h.store.setState({ phone: { ...phone, face: { ...phone.face, skins } } });
    });
    act(() => {
      edge().focus();
    });
    fireEvent.click(edge(), { detail: 0 });
    expect(pose(h)).toBe(1);
    expect(document.querySelector("[data-lid-edge]")).toBeNull();
    expect(document.querySelector("[data-pose-switch]")).toHaveFocus();
  });
});
