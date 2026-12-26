// SPDX-License-Identifier: MPL-2.0
// A bar's parts giving way for room (`./giveWay.ts`) on bars measured by hand: the tests' page lays nothing out, so a
// bar states its width (`data-room`) and its last item where it ends (`data-ends`), and both boxes are read from there.
// `Bar` is a row of parts; `PageBar` one as Home's is laid out, walked over every width of a window: words that are
// icons on a narrower one, and, where nothing cuts its overflow, scrollbars that take of its room.
// (`../../../test/bar-widths.mjs` walks the page's own in a browser.)

import { act, cleanup, render } from "@testing-library/react";
import { useLayoutEffect, useRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi, type MockInstance } from "vitest";

import { resized, watchResizes } from "../../test/resize";
import { useGiveWay } from "./giveWay";

/** What the bar holds that never gives way, px. */
const BASE = 200;
/** What each part takes, in the order they give way, px. */
const PARTS = [40, 60, 30, 50];

/** The levels the bar was drawn at, every render, in order. */
let drawn: number[] = [];

/** The animation frames asked for. */
let frames: FrameRequestCallback[] = [];

/** The boxes read. */
let read: MockInstance<() => DOMRect>;

const sum = (parts: number[], away: number) => parts.reduce((s, w, i) => s + (away > i ? 0 : w), 0);

/** A bar measured by hand: `room` wide, its content `base` and the parts not given way; `holds`: its owner's word that
 *  it holds other items. */
function Bar({
  room,
  parts = PARTS,
  base = BASE,
  holds,
}: {
  room: number;
  parts?: number[];
  base?: number;
  holds?: boolean;
}) {
  const bar = useRef<HTMLElement>(null);
  const away = useGiveWay(bar, parts.length, holds);
  drawn.push(away);
  return (
    <header ref={bar} data-room={room} data-give-way={away}>
      <span data-ends={base + sum(parts, away)} />
    </header>
  );
}

/** A bar whose item is 380 px wide after each render, whatever width it took before. */
function Answering() {
  const bar = useRef<HTMLElement>(null);
  const item = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    item.current?.setAttribute("data-ends", "380");
  });
  drawn.push(useGiveWay(bar, PARTS.length));
  return (
    <header ref={bar} data-room={400}>
      <span ref={item} />
    </header>
  );
}

/** A scrollbar's width, px (`@ngfxe/ui-kit`'s styles). */
const SCROLLBAR = 8;
/** What `PageBar`'s parts take, in the order they give way, px (Home's bar's, about). */
const PAGE_PARTS = [80, 150, 60, 80, 90, 50, 60, 50];
/** The titles walked, and every how many px of the window: the phones' names take 85 to 109 px by the page's scale,
 *  seldom whole ones. */
const TITLES = [
  [97, 1],
  [88.4, 5],
  [105.7, 5],
] as const;

/** What Home's bar holds at the level `away` in `room` px with a title `title` px wide: a word and a field from 1280
 *  and 1024 px on, icons under them. */
const pageContent = (title: number, away: number, room: number) =>
  315 + title + sum(PAGE_PARTS, away) + (room >= 1280 ? 72 : 24) + (room >= 1024 ? 220 : 32);

/** Home's bar in a window `win` wide; `cut`: what runs past its end is cut there, else the page has scrollbars then, and
 *  the bar that much less room. */
function PageBar({ win, title, cut = true }: { win: number; title: number; cut?: boolean }) {
  const bar = useRef<HTMLElement>(null);
  const away = useGiveWay(bar, PAGE_PARTS.length);
  drawn.push(away);
  const room = !cut && pageContent(title, away, win) > win ? win - SCROLLBAR : win;
  return (
    <header ref={bar} data-room={room} data-give-way={away}>
      <span data-ends={pageContent(title, away, room)} />
    </header>
  );
}

/** The window told it has another size, as a browser tells it before it draws. */
function windowResized() {
  act(() => {
    window.dispatchEvent(new Event("resize"));
  });
}

/** The next animation frame. */
function frame() {
  const due = frames;
  frames = [];
  act(() => {
    for (const f of due) f(0);
  });
}

/** The levels drawn since the last look. */
function levels(): number[] {
  const l = drawn;
  drawn = [];
  return l;
}

/** The level the bar stands at. */
const level = (at: HTMLElement) => Number(at.querySelector("header")?.getAttribute("data-give-way"));

beforeEach(() => {
  drawn = [];
  frames = [];
  watchResizes();
  vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => frames.push(f));
  vi.stubGlobal("cancelAnimationFrame", () => {
    frames = [];
  });
  read = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    return new DOMRect(0, 0, Number(this.dataset.room ?? this.dataset.ends ?? 0), 0);
  });
  // no style of the page's reaches these bars; read for each look, it would take nearly all of the walks' time
  const plain = getComputedStyle(document.body);
  vi.spyOn(window, "getComputedStyle").mockReturnValue(plain);
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("a bar's parts giving way for room", () => {
  it("gives none way where the bar holds it all", () => {
    render(<Bar room={400} />);
    expect(levels()).toEqual([0]);
  });

  it("gives them way in their order until the content fits", () => {
    // 380 at first, 340 without the first, 280 without the second, 250 without the third
    const { container } = render(<Bar room={270} />);
    expect(levels()).toEqual([0, 1, 2, 3]);
    expect(level(container)).toBe(3);
  });

  it("passes over a part the bar does not hold", () => {
    render(<Bar room={270} parts={[0, 60, 30, 50]} />);
    expect(levels()).toEqual([0, 1, 2, 3]);
  });

  it("gives no more way than the bar names, where nothing fits", () => {
    render(<Bar room={100} />);
    expect(levels()).toEqual([0, 1, 2, 3, 4]);
    windowResized();
    expect(levels()).toEqual([]);
  });

  it("starts from the whole bar as the window resizes, and holds what a bar opened at that width holds", () => {
    const { rerender, container } = render(<Bar room={270} />);
    for (const [room, holds] of [
      [300, 2],
      [400, 0],
      [330, 2],
      [279, 3],
      [280, 2],
      [379, 1],
      [150, 4],
      [380, 0],
    ] as const) {
      rerender(<Bar room={room} />);
      drawn = [];
      windowResized();
      expect(levels()).toEqual([0, 1, 2, 3, 4].slice(0, holds + 1));
      expect(level(container)).toBe(holds);
    }
  });

  it("reads fractions: content a third of a pixel past the end gives way, a layout's rounding does not", () => {
    const { rerender, container } = render(<Bar room={379.67} />);
    expect(level(container)).toBe(1);
    rerender(<Bar room={379.95} />);
    windowResized();
    expect(level(container)).toBe(0);
  });

  it("gives way for a hit area that reaches past the end, though every box fits", () => {
    // the boxes end at 380 px, the last control's hit area 2 px on: the bar's scroll width alone has it
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(function (this: HTMLElement) {
      return Number(this.dataset.room ?? 0);
    });
    vi.spyOn(HTMLElement.prototype, "scrollWidth", "get").mockImplementation(function (this: HTMLElement) {
      const ends = Number(this.querySelector<HTMLElement>("[data-ends]")?.dataset.ends ?? 0);
      return Math.max(this.clientWidth, ends + 2);
    });
    const { rerender, container } = render(<Bar room={381} />);
    expect(level(container)).toBe(1);
    rerender(<Bar room={382} />);
    windowResized();
    expect(level(container)).toBe(0);
  });

  it("looks at nothing in a render that changes no width", () => {
    const { rerender } = render(<Bar room={270} />);
    resized();
    levels();
    read.mockClear();
    for (let i = 0; i < 5; i++) rerender(<Bar room={270} />);
    expect(read).not.toHaveBeenCalled();
    // drawn as often as it was asked to, no more
    expect(levels()).toEqual([3, 3, 3, 3, 3]);
  });

  it("looks again at the next frame where an item alone changed, once", () => {
    const { rerender, container } = render(<Bar room={270} />);
    resized();
    expect(frames).toHaveLength(0);
    rerender(<Bar room={270} base={100} />);
    levels();
    resized();
    resized();
    expect(levels()).toEqual([]);
    expect(frames).toHaveLength(1);
    frame();
    // 280 with every part, 240 without the first
    expect(levels()).toEqual([0, 1]);
    expect(level(container)).toBe(1);
    resized();
    expect(frames).toHaveLength(0);
  });

  it("starts again in the same drawing where its owner puts items into the bar or takes them out", () => {
    // the window wide again, and only then the tools that a phone's window has not
    const { rerender, container } = render(<Bar room={270} holds={false} />);
    rerender(<Bar room={400} holds={false} />);
    windowResized();
    expect(level(container)).toBe(0);
    levels();
    rerender(<Bar room={400} base={300} holds />);
    // 480 with every part, 440 without the first, 380 without the second
    expect(levels()).toEqual([0, 0, 1, 2]);
    expect(level(container)).toBe(2);
    rerender(<Bar room={400} holds={false} />);
    expect(levels()).toEqual([2, 0]);
    // no width of the bar's changed with it: nothing to look for
    rerender(<Bar room={400} holds />);
    expect(levels()).toEqual([0]);
    resized();
    expect(frames).toHaveLength(0);
  });

  it("starts no second round for an item that answers the first by its own width", () => {
    const { container } = render(<Answering />);
    levels();
    const grows = () => {
      container.querySelector("span")?.setAttribute("data-ends", "390");
      resized();
    };
    grows();
    frame();
    // one round, which left the item at 380 px; as it takes its 390 again, no other
    expect(levels()).toEqual([0]);
    grows();
    expect(frames).toHaveLength(0);
  });

  it("holds the least that must give way at every width of a window, in one round, whatever came before", () => {
    const wrong: string[] = [];
    let most = 0;
    for (const [title, by] of TITLES) {
      const { rerender, container, unmount } = render(<PageBar win={320} title={title} />);
      const look = (win: number) => {
        rerender(<PageBar win={win} title={title} />);
        drawn = [];
        windowResized();
        const round = levels();
        most = Math.max(most, round.length);
        const least = PAGE_PARTS.findIndex((_, away) => pageContent(title, away, win) <= win + 0.2);
        const at = `${String(title)} px of title at ${String(win)} px`;
        if (level(container) !== (least < 0 ? PAGE_PARTS.length : least))
          wrong.push(`${at}: ${String(level(container))}`);
        if (round.some((l, i) => l !== i)) wrong.push(`${at}: ${round.join(" ")}`);
        windowResized();
        resized();
        if (levels().length > 0 || frames.length > 0) wrong.push(`${at}: again`);
      };
      for (let win = 320; win <= 1600; win += by) look(win);
      for (let win = 1600; win >= 320; win -= 3 * by) look(win);
      unmount();
    }
    expect(wrong).toEqual([]);
    expect(most).toBeLessThanOrEqual(PAGE_PARTS.length + 1);
  });

  it("settles even where its overflow takes of its own room", () => {
    const wrong: string[] = [];
    for (const [title, by] of TITLES) {
      const { rerender, container, unmount } = render(<PageBar win={320} title={title} cut={false} />);
      for (let win = 320; win <= 1600; win += by) {
        rerender(<PageBar win={win} title={title} cut={false} />);
        drawn = [];
        windowResized();
        const round = levels();
        const stands = level(container);
        for (let i = 0; i < 3; i++) {
          windowResized();
          resized();
          frame();
        }
        if (round.length > PAGE_PARTS.length + 1 || levels().length > 0 || level(container) !== stands)
          wrong.push(`${String(title)} px of title at ${String(win)} px`);
      }
      unmount();
    }
    expect(wrong).toEqual([]);
  });
});
