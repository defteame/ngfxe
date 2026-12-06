// SPDX-License-Identifier: MPL-2.0
// A bar's parts giving way for room (`./giveWay.ts`) on a bar measured by hand: the tests' page lays nothing out, so
// the bar states its content's width (`data-content`: its base and each part still there) and its room (`data-room`),
// and the page's widths are read from there.

import { render } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { resized, watchResizes } from "../../test/resize";
import { useGiveWay } from "./giveWay";

/** What the bar holds that never gives way, px. */
const BASE = 200;
/** What each part takes, in the order they give way, px. */
const PARTS = [40, 60, 30, 50];

/** The levels the bar was drawn at, every render, in order. */
let drawn: number[] = [];

/** A bar measured by hand: `room` wide, its content its base and the parts not given way. */
function Bar({ room, parts = PARTS }: { room: number; parts?: number[] }) {
  const bar = useRef<HTMLElement>(null);
  const away = useGiveWay(bar, parts.length);
  drawn.push(away);
  const content = BASE + parts.reduce((sum, w, i) => sum + (away > i ? 0 : w), 0);
  return <header ref={bar} data-room={room} data-content={content} data-give-way={away} />;
}

/** The distinct levels drawn, in order. */
function levels(): number[] {
  return drawn.filter((l, i) => i === 0 || l !== drawn[i - 1]);
}

beforeEach(() => {
  drawn = [];
  watchResizes();
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(function (this: HTMLElement) {
    return Number(this.getAttribute("data-room") ?? 0);
  });
  vi.spyOn(HTMLElement.prototype, "scrollWidth", "get").mockImplementation(function (this: HTMLElement) {
    return Math.max(Number(this.getAttribute("data-room") ?? 0), Number(this.getAttribute("data-content") ?? 0));
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("a bar's parts giving way for room", () => {
  it("gives none way where the bar holds it all", () => {
    render(<Bar room={400} />);
    expect(levels()).toEqual([0]);
    resized();
    expect(levels()).toEqual([0]);
  });

  it("gives them way in their order until the content fits", () => {
    // 380 at first, 340 without the first, 280 without the second, 250 without the third
    const { container } = render(<Bar room={270} />);
    expect(levels()).toEqual([0, 1, 2, 3]);
    expect(container.querySelector("header")).toHaveAttribute("data-give-way", "3");
  });

  it("passes over a part the bar does not hold", () => {
    render(<Bar room={270} parts={[0, 60, 30, 50]} />);
    expect(levels()).toEqual([0, 1, 2, 3]);
  });

  it("gives no more way than the bar names, where nothing fits", () => {
    render(<Bar room={100} />);
    expect(levels()).toEqual([0, 1, 2, 3, 4]);
    resized();
    expect(levels()).toEqual([0, 1, 2, 3, 4]);
  });

  it("brings them back one at a time as the room grows to what the level before needed", () => {
    const { rerender } = render(<Bar room={270} />);
    // 280 needed for the second's level: 300 brings the third back, not the second (340)
    rerender(<Bar room={300} />);
    resized();
    expect(levels()).toEqual([0, 1, 2, 3, 2]);
    // 400 brings them all back
    rerender(<Bar room={400} />);
    resized();
    expect(levels()).toEqual([0, 1, 2, 3, 2, 1, 0]);
    // and narrower again, the way they went
    rerender(<Bar room={330} />);
    resized();
    expect(levels()).toEqual([0, 1, 2, 3, 2, 1, 0, 1, 2]);
  });

  it("never swings at the edge: the level stays while the room is short of what the one before needed", () => {
    const { rerender } = render(<Bar room={270} />);
    // the second's level needed 280
    rerender(<Bar room={279} />);
    resized();
    resized();
    expect(levels()).toEqual([0, 1, 2, 3]);
    rerender(<Bar room={280} />);
    resized();
    resized();
    expect(levels()).toEqual([0, 1, 2, 3, 2]);
  });
});
