// SPDX-License-Identifier: MPL-2.0
// A scrolling area that keeps the keyboard's focus ring in view: a control the keyboard focused inside it is scrolled
// into view at the next frame, at once and by the least; a click's focus, or one gone by then, moves nothing.

import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { FOCUS_ROOM, focusRoom, keepRingInView } from "./focus-room";

/** The frames asked for, run when the test says. */
let frames: FrameRequestCallback[] = [];

beforeEach(() => {
  frames = [];
  vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => frames.push(f));
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** A button in a marked area, `:focus-visible` as `keyboard` says, its scrolls into view counted. */
function area(keyboard: boolean) {
  render(
    <main {...focusRoom}>
      <button type="button">Start</button>
    </main>,
  );
  const b = screen.getByRole("button", { name: "Start" });
  const matches = b.matches.bind(b);
  vi.spyOn(b, "matches").mockImplementation((sel: string) => (sel === ":focus-visible" ? keyboard : matches(sel)));
  const scroll = vi.fn();
  b.scrollIntoView = scroll;
  return { b, scroll };
}

describe("a scrolling area that keeps the focus ring in view", () => {
  it("carries its mark", () => {
    area(true);
    expect(document.querySelector("main")?.hasAttribute(FOCUS_ROOM)).toBe(true);
  });

  it("scrolls the keyboard's focused control into view at the next frame, at once and by the least", () => {
    const { b, scroll } = area(true);
    b.focus();
    expect(scroll).not.toHaveBeenCalled();
    for (const f of frames) f(0);
    expect(scroll).toHaveBeenCalledTimes(1);
    expect(scroll).toHaveBeenCalledWith({ block: "nearest", inline: "nearest" });
  });

  it("leaves a click's focus where it is", () => {
    const { b, scroll } = area(false);
    b.focus();
    for (const f of frames) f(0);
    expect(scroll).not.toHaveBeenCalled();
  });

  it("leaves a focus gone by the next frame", () => {
    const { b, scroll } = area(true);
    b.focus();
    b.blur();
    for (const f of frames) f(0);
    expect(scroll).not.toHaveBeenCalled();
    keepRingInView(b);
    expect(scroll).not.toHaveBeenCalled();
  });
});
