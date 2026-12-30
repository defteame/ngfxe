// SPDX-License-Identifier: MPL-2.0
// The sound that the browser holds back until a tap, said at the stage's foot on every phone and in every window: once
// a hold, gone at the next tap, as the sound comes through, or after four seconds; the phone never moves for it.

import { act, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { HELD_SAID_MS } from "../../../model/status/heldWords";
import { SHOWN_AS_KEY } from "../../../store/ui";
import { runningPhone } from "../../../test/app";
import type { Harness } from "../../../test/harness";
import { page } from "../../../test/page";

const note = () => document.querySelector<HTMLElement>('[data-hint="sound"]');
const held = (h: Harness, soundHeld: boolean) => {
  act(() => {
    h.store.setState({ soundHeld });
  });
};

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
});

const WINDOWS: [string, string, Parameters<typeof page>][] = [
  ["a phone's window", "Tap anywhere for sound", [390, 844, true]],
  ["a phone's window on its side", "Tap anywhere for sound", [844, 390, true]],
  ["a narrow window with a mouse", "Click for sound", [390, 844, false]],
  ["a tablet", "Tap anywhere for sound", [820, 1180, true]],
  ["a computer", "Click for sound", [1280, 800, false]],
];

describe("the sound held back", () => {
  it.each(WINDOWS)("is said once on %s, at the stage's foot", async (_, words, at) => {
    page(...at);
    const h = await runningPhone("phone:everyday");
    held(h, true);
    expect(screen.getAllByText(words)).toHaveLength(1);
    expect(note()).toHaveTextContent(words);
    expect(note()?.closest("[data-note-strip]")).not.toBeNull();
    // it goes by itself: no room is made for it
    expect(note()).toHaveAttribute("data-gives", "none");
    expect(document.querySelector<HTMLElement>("[data-phone-room]")?.style.bottom).toBe("0px");
    held(h, false);
    expect(note()).toBeNull();
  });

  it("is said on a phone shown by its screen and keys too", async () => {
    page(844, 390, true);
    const h = await runningPhone("phone:wide", {
      mock: { tickMs: 20, skins: "wide" },
      kept: { [SHOWN_AS_KEY]: JSON.stringify({ "phone:wide": { front: "large" } }) },
    });
    expect(document.querySelector("[data-close-up]")).not.toBeNull();
    held(h, true);
    expect(note()?.closest("[data-note-strip]")).not.toBeNull();
  });

  it("goes at the next tap or after four seconds, and is said again with the next hold alone", async () => {
    page(390, 844, true);
    const h = await runningPhone("phone:everyday");
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    held(h, true);
    expect(note()).not.toBeNull();
    act(() => {
      window.dispatchEvent(Object.assign(new Event("pointerup"), { pointerType: "touch" }));
    });
    expect(note()).toBeNull();
    act(() => {
      vi.advanceTimersByTime(HELD_SAID_MS);
    });
    expect(note()).toBeNull();
    held(h, false);
    held(h, true);
    expect(note()).not.toBeNull();
    act(() => {
      vi.advanceTimersByTime(HELD_SAID_MS);
    });
    expect(note()).toBeNull();
  });

  it("is not said where the person turned the sound off, nor with the phone alone on the screen", async () => {
    const h = await runningPhone("phone:everyday");
    act(() => {
      h.store.getState().setImmersive(true);
    });
    held(h, true);
    expect(note()).toBeNull();
    act(() => {
      h.store.getState().setImmersive(false);
      h.store.setState((s) => ({ phone: s.phone && { ...s.phone, options: { ...s.phone.options, sound: false } } }));
    });
    expect(note()).toBeNull();
  });
});
