// SPDX-License-Identifier: MPL-2.0
// The status bar fitted to its room (`./useBarFit.ts`) on a bar laid out by hand: the tests' page lays nothing out, so
// the bar sets each item's place itself (`data-l`, `data-r`) from its shape and room, and the page's boxes are read
// from there.

import { act, render } from "@testing-library/react";
import { createRef, useImperativeHandle, useRef, useState, type Ref } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { BAR_FIT, barDropsLeft, barShape, type BarShape } from "../../../shared/layout/shell";
import { deliver, watchResizes } from "../../../test/resize";
import { useBarFit } from "./useBarFit";

/** The bar's gap between its items, px. */
const GAP = 12;
/** What each item the bar can drop takes, px; the rest of the meters take `BASE`. */
const TAKES: Record<(typeof BAR_FIT)[number], number> = {
  live: 80,
  relay: 70,
  mark: 60,
  cell: 90,
  words: 40,
};
const BASE = 400;
/** The hint's floor's right edge from the hint's start, px. */
const WORD = 50;
/** A development build's mark in the bar's place, px. */
const MARK = 80;
/** Everything the table's shape holds: what a wide window's bar takes. */
const WHOLE = barShape(1280);
const ALL = BASE + BAR_FIT.reduce((sum, k) => sum + TAKES[k], 0);

/** The shapes the bar was drawn in, every render, in order. */
let drawn: BarShape[] = [];
/** A mark stands in the bar's place (the page's, put there outside the bar's own drawing). */
let marked = false;

/** A status bar laid out by hand: `room` wide, the hint taking what the meters (and a mark) leave. */
function Bar({ table, room, fitKey, word = true }: { table: BarShape; room: number; fitKey: string; word?: boolean }) {
  const bar = useRef<HTMLElement>(null);
  const shape = useBarFit(bar, table, fitKey);
  drawn.push(shape);
  const meters = BASE + BAR_FIT.reduce((sum, k) => sum + (shape[k] ? TAKES[k] : 0), 0);
  const mark = marked ? MARK + GAP : 0;
  const hint = Math.max(0, room - GAP - meters - mark);
  const from = hint + GAP;
  return (
    <footer ref={bar} data-l={0} data-r={room}>
      <div data-hint="" data-l={0} data-r={hint}>
        {word ? <span data-hint-floor="" data-l={0} data-r={WORD} /> : null}
      </div>
      <div data-meters="" data-l={from} data-r={from + meters} />
      <span data-diag-slot="" data-l={from + meters + (marked ? GAP : 0)} data-r={from + meters + mark} />
    </footer>
  );
}

/** Another part of the page, beside the bar: what it draws is what of its updates has been drawn; `ref`, how it is told
 *  something new. */
function Witness({ ref }: { ref: Ref<(n: number) => void> }) {
  const [n, setN] = useState(0);
  useImperativeHandle(ref, () => setN, []);
  return <span data-witness={n} />;
}

/** The distinct shapes drawn, in order. */
function shapes(): BarShape[] {
  return drawn.filter((s, i) => i === 0 || JSON.stringify(s) !== JSON.stringify(drawn[i - 1]));
}

/** `WHOLE` less these items. */
function less(...gone: (typeof BAR_FIT)[number][]): BarShape {
  return { ...WHOLE, ...Object.fromEntries(gone.map((k) => [k, false])) };
}

/** The frames the page asked for (`requestAnimationFrame`), run by `nextFrame`: the tests' page draws none of its own. */
let frames = new Map<number, FrameRequestCallback>();
let lastFrame = 0;

/** The next frame's callbacks run, as a browser runs them before it draws the frame. */
function nextFrame() {
  const due = [...frames.values()];
  frames = new Map();
  for (const f of due) f(performance.now());
}

/** The page's resize observations delivered, then the next frame drawn. */
function resized() {
  act(() => {
    deliver();
  });
  act(() => {
    nextFrame();
  });
}

beforeEach(() => {
  drawn = [];
  marked = false;
  watchResizes();
  frames = new Map();
  vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => {
    lastFrame++;
    frames.set(lastFrame, f);
    return lastFrame;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => {
    frames.delete(id);
  });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const l = Number(this.getAttribute("data-l") ?? 0);
    const r = Number(this.getAttribute("data-r") ?? 0);
    return new DOMRect(l, 0, r - l, 20);
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("the status bar fitted to its room", () => {
  it("keeps the table's shape where the bar holds it all", () => {
    render(<Bar table={WHOLE} room={ALL + GAP + 200} fitKey="k" />);
    expect(shapes()).toEqual([WHOLE]);
  });

  it("drops in the table's own order until the hint's floor stands whole", () => {
    // the meters leave the hint nothing: what is live goes, then the words of a gateway that fails, and the floor fits
    render(<Bar table={WHOLE} room={ALL - 20} fitKey="k" />);
    expect(shapes()).toEqual([WHOLE, less("live"), less("live", "relay")]);
  });

  it("drops for an item past the bar's end, a floor or none", () => {
    // no floor to stand whole (no phone): the meters 12 px past the bar's end
    render(<Bar table={WHOLE} room={ALL} fitKey="k" word={false} />);
    expect(shapes()).toEqual([WHOLE, less("live")]);
  });

  it("where nothing fits, stops after as many passes as it has items to drop, one item each", async () => {
    render(<Bar table={WHOLE} room={100} fitKey="k" />);
    const most = barDropsLeft(WHOLE);
    expect(most).toBe(BAR_FIT.length);
    // every droppable item gone, one a pass, in order; the hint and the size never
    expect(shapes()).toEqual(BAR_FIT.map((_, i) => less(...BAR_FIT.slice(0, i))).concat([less(...BAR_FIT)]));
    expect(shapes()).toHaveLength(most + 1);
    // and it stops there: no render more, however long it is left
    const renders = drawn.length;
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 50));
    });
    expect(drawn.length).toBe(renders);
  });

  it("tries the table's shape again when what the bar holds changes", () => {
    const { rerender } = render(<Bar table={WHOLE} room={ALL - 20} fitKey="relay" />);
    expect(shapes().at(-1)).toEqual(less("live", "relay"));
    // the gateway's meter gone (its own key), the room the same and now enough for the whole
    rerender(<Bar table={WHOLE} room={ALL + GAP + 200} fitKey="no relay" />);
    expect(shapes().at(-1)).toEqual(WHOLE);
  });

  it("tries the table's shape again when the bar's own size changes, back and forth across a drop's edge, and holds still between", () => {
    // 1 px short of the whole: what is live goes
    const short = ALL + GAP + WORD - 1;
    const { rerender } = render(<Bar table={WHOLE} room={short} fitKey="k" />);
    expect(shapes().at(-1)).toEqual(less("live"));
    for (let turn = 0; turn < 3; turn++) {
      // wider (a zoom, a font, a window): seen by the bar's watcher, the whole tried again and kept
      rerender(<Bar table={WHOLE} room={short + 2} fitKey="k" />);
      resized();
      expect(shapes().at(-1)).toEqual(WHOLE);
      // a delivery with no size changed is no reset: nothing drawn again
      const still = drawn.length;
      resized();
      expect(drawn.length).toBe(still);
      // narrower again: it goes again, and stays gone
      rerender(<Bar table={WHOLE} room={short} fitKey="k" />);
      resized();
      expect(shapes().at(-1)).toEqual(less("live"));
      const again = drawn.length;
      resized();
      expect(drawn.length).toBe(again);
    }
  });

  it("draws nothing inside the watcher's delivery -- the page's other pending updates wait for their own time -- and fits the bar again at the next frame", () => {
    // 1 px short of the whole: what is live goes
    const short = ALL + GAP + WORD - 1;
    const witness = createRef<(n: number) => void>();
    const page = (room: number) => (
      <>
        <Bar table={WHOLE} room={room} fitKey="k" />
        <Witness ref={witness} />
      </>
    );
    const { rerender, container } = render(page(short));
    expect(shapes().at(-1)).toEqual(less("live"));
    // the bar's room wider (a window resized), and an update of the page's own made and not yet drawn: a window's
    // resize leaves one (an update made in a `resize` listener is drawn at React's own time) -- the witness's here
    rerender(page(short + 2));
    const said = () => container.querySelector("[data-witness]")?.getAttribute("data-witness");
    // the update and the delivery outside a test's `act`, as a browser makes them
    const env = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean | undefined };
    const acting = env.IS_REACT_ACT_ENVIRONMENT;
    env.IS_REACT_ACT_ENVIRONMENT = false;
    try {
      const tell = witness.current;
      if (tell === null) throw new Error("the witness took no ref");
      tell(1);
      deliver();
      // nothing drawn inside the delivery: a synchronous draw there draws every update then pending with it (React's
      // `flushSync`), and in a browser that resized the stage, shallower than the bar, inside the bar's delivery: the
      // browser's "ResizeObserver loop" error
      expect(said()).toBe("0");
      expect(shapes().at(-1)).toEqual(less("live"));
    } finally {
      env.IS_REACT_ACT_ENVIRONMENT = acting;
    }
    // the next frame: the table's shape tried again and kept, before it is drawn
    act(() => {
      nextFrame();
    });
    expect(shapes().at(-1)).toEqual(WHOLE);
    expect(said()).toBe("1");
  });

  it("fits again when a mark comes into the bar's place, and when it goes", async () => {
    const { container } = render(<Bar table={WHOLE} room={ALL + GAP + 100} fitKey="k" />);
    expect(shapes().at(-1)).toEqual(WHOLE);
    const slot = container.querySelector("[data-diag-slot]");
    if (!slot) throw new Error("no place for the mark");
    const mark = document.createElement("button");
    // the mark takes 92 px of the hint's 100: its floor no longer whole, so what is live goes
    await act(async () => {
      marked = true;
      slot.append(mark);
      await Promise.resolve();
    });
    expect(shapes().at(-1)).toEqual(less("live"));
    await act(async () => {
      marked = false;
      mark.remove();
      await Promise.resolve();
    });
    expect(shapes().at(-1)).toEqual(WHOLE);
  });
});
