// SPDX-License-Identifier: MPL-2.0
// A scrolling area that keeps the keyboard's focus ring in view: a control the keyboard focused inside it is scrolled
// into view at the next frame, at once and by the least; a click's focus, or one gone by then, moves nothing. An area
// that takes another size keeps the control that has the keyboard in view.

import { cleanup, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { FOCUS_ROOM, focusRoom, keepRingInView, readWhole, useFocusKept } from "./focus-room";
import { Dialog } from "./patterns/dialog";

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

describe("a text that takes the focus whole as its window opens", () => {
  it("scrolls nothing, and has the keyboard back from what takes it outside the window", async () => {
    render(
      <>
        <button type="button">A menu on its way out</button>
        <Dialog open title="Guide" onClose={() => undefined} initialFocus={() => document.querySelector("article")}>
          <article {...readWhole}>What it is</article>
        </Dialog>
      </>,
    );
    const text = await screen.findByRole("article");
    const matches = text.matches.bind(text);
    vi.spyOn(text, "matches").mockImplementation((sel: string) => sel === ":focus-visible" || matches(sel));
    const scroll = vi.fn();
    text.scrollIntoView = scroll;
    expect(document.activeElement).toBe(text);
    keepRingInView(text);
    for (const f of frames) f(0);
    expect(scroll).not.toHaveBeenCalled();
    screen.getByRole("button", { name: "A menu on its way out", hidden: true }).focus();
    expect(document.activeElement).toBe(text);
  });
});

describe("an area that takes another size", () => {
  it("brings the field being typed in back into view, and nothing where the focus is elsewhere", () => {
    let resized: () => void = () => undefined;
    const [watched, left] = [vi.fn(), vi.fn()];
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(f: () => void) {
          resized = f;
        }
        observe = watched;
        disconnect = left;
      },
    );
    function Area() {
      const [el, setEl] = useState<HTMLElement | null>(null);
      useFocusKept(el);
      return (
        <>
          <main ref={setEl}>
            <input aria-label="From" />
          </main>
          <input aria-label="Elsewhere" />
        </>
      );
    }
    const { unmount } = render(<Area />);
    // its outer size: a scrollbar taken away as sizes are told changes the inner one too late
    expect(watched.mock.calls).toEqual([[document.querySelector("main"), { box: "border-box" }]]);
    const field = (name: string) => {
      const at = screen.getByRole("textbox", { name });
      const scroll = vi.fn();
      at.scrollIntoView = scroll;
      vi.spyOn(at, "matches").mockReturnValue(true);
      return { at, scroll };
    };
    const [from, elsewhere] = [field("From"), field("Elsewhere")];
    from.at.focus();
    resized();
    expect(from.scroll).toHaveBeenCalledTimes(1);
    elsewhere.at.focus();
    resized();
    expect([from.scroll.mock.calls.length, elsewhere.scroll.mock.calls.length]).toEqual([1, 0]);
    unmount();
    expect(left).toHaveBeenCalledTimes(1);
  });
});
