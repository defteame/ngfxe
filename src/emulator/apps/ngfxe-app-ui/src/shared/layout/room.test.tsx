// SPDX-License-Identifier: MPL-2.0
// The room the phone has with the menu at the stage's left: the menu's shape and width by the window's width, the phone
// as large with the menu expanded as collapsed in common windows, the room as the stage is laid out (never the visual
// viewport), when a new fit is taken, and what the status bar holds at a width.

import { act, render } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { DESKTOP_LAYOUT, LayoutProvider, type Layout } from "@ngfxe/ui-kit/layout";

import type { Face } from "../../core/types";
import { deliver, resized, watchResizes } from "../../test/resize";
import { barFace, photoSkin } from "../../test/skins";
import { genericPresenter } from "../../model/skin/genericPresenter";
import { photoPresenter } from "../../model/skin/photoPresenter";
import type { Presenter } from "../../model/skin/presenter";
import {
  bars,
  isStep,
  laidOutRoom,
  midDrag,
  menuWidth,
  NO_INSETS,
  RoomChanges,
  SETTLE_MS,
  stageRoom,
  useStageRoom,
  type Room,
  standsAt,
} from "./room";
import { BAR, BAR_FIT, barDropsLeft, barShape, barShapeLess, MENU, menuMode } from "./shell";
import { ShellProvider } from "./ShellProvider";
import { layoutWindow } from "./window";
import { fitScale } from "../../model/skin/scene";

const win = (width: number, height: number, dpr = 1) => ({ width, height, dpr });

const face = (w = 128, h = 128): Face => barFace(w, h);

/** The built-in photos' proportions (`modules/ngfxe-assets/skins/rh-20`, `rm-37`: the picture, its display, its frame). */
const PHOTO_6220 = photoSkin([520, 1000], [83, 22, 437, 966], [183, 216, 245, 247]);

/** "As large as fits" a presenter's scene in a room. */
const fits = (p: Presenter, room: ReturnType<typeof stageRoom>) =>
  fitScale(room, (scale) => p.layout({ pose: 0, views: p.shown(0), scale, dpr: room.dpr }));

describe("the menu's shape in a window", () => {
  it("is beside the stage from 1024 px, its rail with a sheet from 640 px, a sheet alone under that", () => {
    expect([1920, 1280, 1024].map((w) => menuMode(w))).toEqual(["dock", "dock", "dock"]);
    expect([1023, 800, 640].map((w) => menuMode(w))).toEqual(["rail", "rail", "rail"]);
    expect([639, 390].map((w) => menuMode(w))).toEqual(["sheet", "sheet"]);
    expect(MENU).toMatchObject({ dockFrom: 1024, railFrom: 640 });
  });

  it("is the sheet alone on a window too short for the rail's icons: a phone turned on its side", () => {
    // an iPhone SE, a 15, a Pro Max and a large Android turned: the sheet; a tablet turned either way keeps its shape
    expect(
      [
        [667, 375],
        [844, 390],
        [932, 430],
        [915, 412],
      ].map(([w, h]) => menuMode(w ?? 0, h)),
    ).toEqual(["sheet", "sheet", "sheet", "sheet"]);
    expect(menuMode(820, 1180)).toBe("rail");
    expect(menuMode(1180, 820)).toBe("dock");
    expect(menuWidth(false, 844, 390)).toBe(0);
    expect(stageRoom(win(844, 390, 3), false).width).toBe(844);
  });

  it("takes its width from the stage expanded, its rail's collapsed; on a narrow window the rail's, or nothing", () => {
    expect(menuWidth(true, 1280)).toBe(400);
    expect(menuWidth(false, 1280)).toBe(48);
    // the comfortable density's wider panel, from 1280 px
    expect(menuWidth(true, 1280, Infinity, true)).toBe(448);
    expect(stageRoom(win(1280, 720), true, NO_INSETS, "desktop", false, "comfortable").width).toBe(1280 - 448);
    // a narrow window never has the expanded menu beside the stage (it is a sheet over the page)
    expect(menuWidth(true, 800)).toBe(48);
    expect(menuWidth(false, 800)).toBe(48);
    expect(menuWidth(true, 390)).toBe(0);
    // the bars as drawn (each theme's and density's: ./barHeights.test.ts)
    expect(bars()).toMatchObject({ top: 48, bottom: 32 });
    expect(stageRoom(win(1280, 720), true)).toEqual({ width: 880, height: 720 - bars().top - bars().bottom, dpr: 1 });
    expect(stageRoom(win(1280, 720), false).width).toBe(1232);
    expect(stageRoom(win(390, 844, 3), true)).toEqual({ width: 390, height: 764, dpr: 3 });
    expect(stageRoom(win(800, 600, 0), false).dpr).toBe(1);
  });
});

describe("the layout's rule", () => {
  const windows: [string, ReturnType<typeof win>][] = [
    ["1280 × 720", win(1280, 720)],
    ["1366 × 768", win(1366, 768)],
    ["1440 × 900", win(1440, 900)],
    ["1920 × 1080", win(1920, 1080)],
    ["1920 × 1080 at 150 %", win(1280, 720, 1.5)],
    ["2560 × 1440 at 125 %", win(2048, 1152, 1.25)],
    ["3840 × 2160 at 200 %", win(1920, 1080, 2)],
  ];
  const photo = photoPresenter(barFace(128, 128, [PHOTO_6220]), PHOTO_6220);
  const phones: [string, Presenter | null][] = [
    ["the 6220's photo", photo],
    ["the drawn phone", genericPresenter(face(), null)],
    ["a drawn phone of a taller screen", genericPresenter(face(128, 160), null)],
  ];

  it("keeps the phone's scale the same with the menu expanded and collapsed", () => {
    for (const [, w] of windows) {
      for (const [what, p] of phones) {
        if (!p) throw new Error(`${what}: no presenter`);
        expect(fits(p, stageRoom(w, true))).toBe(fits(p, stageRoom(w, false)));
      }
    }
  });
});

/** The page's root laid out at this size (a test's document has no layout: its client box is none). */
function laidOut(width: number, height: number): void {
  const root = document.documentElement;
  Object.defineProperty(root, "clientWidth", { configurable: true, value: width });
  Object.defineProperty(root, "clientHeight", { configurable: true, value: height });
}

/** The window's `innerWidth` and `innerHeight` as a browser reports them. */
function inner(width: number, height: number): void {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
  Object.defineProperty(window, "innerHeight", { configurable: true, value: height });
}

afterEach(() => {
  const root = document.documentElement;
  delete (root as { clientWidth?: number }).clientWidth;
  delete (root as { clientHeight?: number }).clientHeight;
  inner(1024, 768);
});

describe("the room as the page lays it out", () => {
  it("is the layout viewport's, which a pinch-zoom leaves as it is; the window's where the page has no layout", () => {
    expect(layoutWindow()).toMatchObject({ width: 1024, height: 768 });
    laidOut(390, 844);
    // iOS's Safari: `innerWidth` and `innerHeight` are the visual viewport's, halved by a pinch to twice the size
    inner(195, 422);
    expect(layoutWindow()).toMatchObject({ width: 390, height: 844 });
  });

  it("is the stage's own box where it is laid out — the bars, the menu and the safe areas left out —, else none", () => {
    expect(laidOutRoom({ clientWidth: 390, clientHeight: 681 }, 3)).toEqual({ width: 390, height: 681, dpr: 3 });
    expect(laidOutRoom({ clientWidth: 0, clientHeight: 0 }, 3)).toBeNull();
    expect(laidOutRoom({ clientWidth: 390, clientHeight: 681 }, 0)?.dpr).toBe(1);
  });

  it("knows a room that a newer one follows: the stage is not laid out at it any more", () => {
    const el = { clientWidth: 888, clientHeight: 366 };
    expect(standsAt(el, { width: 888, height: 366, dpr: 3 })).toBe(true);
    expect(standsAt(el, { width: 932, height: 366, dpr: 3 })).toBe(false);
    // a page that cannot tell has none on its way
    expect(standsAt({ clientWidth: 0, clientHeight: 0 }, { width: 932, height: 366, dpr: 3 })).toBe(true);
    expect(standsAt(null, { width: 932, height: 366, dpr: 3 })).toBe(true);
  });

  it("follows the stage's box, not the window's inner size, when the stage is laid out", () => {
    let seen: Room | null = null;
    function Probe() {
      const at = useRef<HTMLDivElement>(null);
      seen = useStageRoom(false, at);
      return (
        <div
          ref={(el) => {
            at.current = el;
            if (el) {
              Object.defineProperty(el, "clientWidth", { configurable: true, value: 390 });
              Object.defineProperty(el, "clientHeight", { configurable: true, value: 681 });
            }
          }}
        />
      );
    }
    laidOut(390, 844);
    inner(390, 844);
    const { rerender } = render(<Probe />);
    expect(seen).toMatchObject({ width: 390, height: 681 });
    // a pinch-zoom (iOS: the window's inner size halved, and a resize said): the room as it was
    inner(195, 422);
    window.dispatchEvent(new Event("resize"));
    rerender(<Probe />);
    expect(seen).toMatchObject({ width: 390, height: 681 });
  });

  it("is the window's less the safe areas too where a page is laid out under a phone's bars", () => {
    const insets = { top: 47, right: 0, bottom: 34, left: 0 };
    expect(stageRoom(win(390, 844, 3), false, insets)).toEqual({ width: 390, height: 844 - 80 - 81, dpr: 3 });
    expect(stageRoom(win(844, 390, 3), false, { top: 0, right: 47, bottom: 21, left: 47 })).toEqual({
      width: 844 - 94,
      height: 390 - 80 - 21,
      dpr: 3,
    });
  });

  it("in a phone's shell is the window's less its bar, none where the person hid it, the safe areas kept clear either way", () => {
    const insets = { top: 47, right: 0, bottom: 34, left: 0 };
    const line = bars().line;
    expect(stageRoom(win(390, 844, 3), false, insets, "phone").height).toBe(844 - line - 47 - 34);
    // hidden: its row the safe area alone, the stage the rest
    expect(stageRoom(win(390, 844, 3), false, insets, "phone", true).height).toBe(844 - 47 - 34);
    // on its side: the same bar along the side, none under the stage
    const turned = { top: 0, right: 47, bottom: 21, left: 47 };
    const lies = { width: 844 - 47 - 47, height: 390 - 21, dpr: 3 };
    expect(stageRoom(win(844, 390, 3), false, turned, "phone")).toEqual({ ...lies, width: lies.width - line });
    expect(stageRoom(win(844, 390, 3), false, turned, "phone", true)).toEqual(lies);
    // the desktop's bars are no phone's: hiding is not theirs
    expect(stageRoom(win(1280, 720), false, NO_INSETS, "desktop", true)).toEqual(stageRoom(win(1280, 720), false));
  });

  it("is the window's less the bars and the menu where no stage is laid out", () => {
    let seen: Room | null = null;
    function Probe() {
      seen = useStageRoom(true);
      return null;
    }
    inner(1280, 720);
    render(<Probe />);
    expect(seen).toEqual(stageRoom(win(1280, 720, window.devicePixelRatio), true));
  });
});

describe("a window dragged", () => {
  it("settles in a moment: long enough to see a drag go on, short enough not to be seen waiting", () => {
    expect(SETTLE_MS).toBeGreaterThanOrEqual(100);
    expect(SETTLE_MS).toBeLessThanOrEqual(300);
  });

  it("waits only while a window is dragged: never at the phone's first layout, nor at a turn", () => {
    const at = (width: number, height: number, t: number) => ({ room: { width: width, height: height }, at: t });
    // the phone's first layout: the window's guess, then its measured stage a moment later
    expect(midDrag(at(390, 764, 10), at(390, 681, 12), 10)).toBe(false);
    // a drag: the room changed again within the settling time, the phone shown a while
    expect(midDrag(at(1200, 900, 5000), at(1190, 900, 5016), 0)).toBe(true);
    // a resize at a standstill: the last change long before
    expect(midDrag(at(1200, 900, 1000), at(1100, 900, 5000), 0)).toBe(false);
    // a phone turned: its two changes come together, its longer side the other way
    expect(midDrag(at(390, 681, 5000), at(844, 300, 5010), 0)).toBe(false);
    expect(midDrag(null, at(844, 300, 5010), 0)).toBe(false);
  });
});

describe("the status bar's shape in a window", () => {
  it("holds everything on a computer's window and a tablet's, the signs and the speed on a phone's", () => {
    expect(barShape(1280)).toEqual({
      mark: true,
      cell: true,
      live: true,
      relay: true,
      words: true,
      network: true,
      hint: true,
      size: true,
      gauge: true,
      speed: true,
      unsaved: true,
    });
    expect(barShape(1024)).toEqual(barShape(1280));
    // a tablet's window upright: all but the words of a development build's mark, which would move the items
    for (const width of [834, 820]) expect(barShape(width)).toEqual({ ...barShape(1280), mark: false });
    expect(barShape(390)).toEqual({
      mark: false,
      cell: false,
      live: false,
      relay: false,
      words: false,
      network: true,
      hint: false,
      size: false,
      gauge: true,
      speed: true,
      unsaved: true,
    });
  });

  it("drops what it holds in an order as the window narrows: the words beside a sign, the size's steps, what is live", () => {
    const dropped: string[] = [];
    let last = barShape(2000);
    for (let width = 2000; width >= 320; width--) {
      const now = barShape(width);
      for (const k of Object.keys(now) as (keyof typeof now)[]) {
        if (last[k] && !now[k]) dropped.push(k);
        // what is dropped stays dropped
        expect(!last[k] && now[k]).toBe(false);
      }
      last = now;
    }
    expect(dropped).toEqual(["mark", "cell", "size", "live", "relay", "words", "hint"]);
    // a tablet's window upright has the network's name
    expect(BAR.cell).toBeLessThanOrEqual(820);
    // what the bar drops of its own where its room has no place for the table's shape: the same but for the size
    // control (the bar's end's) and the hint (the state's word always stays), first what comes and goes
    expect(BAR_FIT).toEqual(["live", "relay", "mark", "cell", "words"]);
    expect([...BAR_FIT].sort()).toEqual(dropped.filter((k) => k !== "size" && k !== "hint").sort());
  });

  it("drops of its own the items it holds, the first first, never the hint nor the size", () => {
    const whole = barShape(1280);
    expect(barDropsLeft(whole)).toBe(5);
    expect(barShapeLess(whole, 0)).toBe(whole);
    expect(barShapeLess(whole, 2)).toEqual({ ...whole, live: false, relay: false });
    // what the shape does not hold is not counted: at 800 the mark's words and the network's name are gone already
    expect(barDropsLeft(barShape(800))).toBe(3);
    expect(barShapeLess(barShape(800), 1)).toEqual({ ...barShape(800), live: false });
    // never more than it holds: the hint and the size stay
    const none = { ...whole, mark: false, cell: false, live: false, relay: false, words: false };
    expect(barShapeLess(whole, 5)).toEqual(none);
    expect(barShapeLess(whole, 99)).toEqual(none);
  });
});

describe("a turn that a browser draws out in steps", () => {
  const PHONE: Layout = {
    ...DESKTOP_LAYOUT,
    pointer: { fine: false, coarse: true, hover: false },
    viewport: "phone",
    density: "comfortable",
  };
  /** The stage of a phone's page in an iPhone's Chrome as it turns, 16 to 60 ms from step to step: the page's height as
   *  the browser says it less the safe areas, both on their way (its width is the last one's from the first). */
  const LEFT = [208, 242, 275, 324, 335, 342, 344, 346, 347, 347, 347, 348, 348].map((h) => [734, h] as const);
  const UPRIGHT = [368, 822, 813, 784, 773, 766, 761, 758, 755, 754, 753, 752, 751].map((h) => [430, h] as const);

  /** Every room the stage is given while its box takes these sizes, and whether each was waited for; `views`: a page on
   *  its side draws the phone in another view than one that stands. With `true` in a step the bar is hidden in it. */
  function rooms(
    layout: Layout,
    first: readonly [number, number],
    steps: readonly (readonly [number, number, boolean?])[],
    views = false,
  ) {
    vi.useFakeTimers();
    watchResizes();
    const size = { width: first[0], height: first[1] };
    let hidden = false;
    let last = "";
    const given: [number, number, boolean][] = [];
    let rested = false;
    const keeper = {
      roomWillChange: (r: boolean) => {
        rested = r;
      },
      changes: new RoomChanges(),
    };
    function Probe({ stowed }: { stowed: boolean }) {
      const at = useRef<HTMLDivElement>(null);
      const { width, height } = useStageRoom(false, at, keeper, stowed);
      if (last !== `${String(width)} ${String(height)}`) given.push([width, height, rested]);
      last = `${String(width)} ${String(height)}`;
      return (
        <div
          ref={(el) => {
            at.current = el;
            if (!el) return;
            Object.defineProperty(el, "clientWidth", { configurable: true, get: () => size.width });
            Object.defineProperty(el, "clientHeight", { configurable: true, get: () => size.height });
          }}
        />
      );
    }
    const drawn = () => (
      <LayoutProvider layout={layout}>
        <ShellProvider host="web">
          <Probe key={views && size.width > size.height ? "sideways" : "upright"} stowed={hidden} />
        </ShellProvider>
      </LayoutProvider>
    );
    const page = render(drawn());
    act(() => {
      vi.advanceTimersByTime(5000);
    });
    given.length = 0;
    for (const [width, height, away = false] of steps)
      act(() => {
        Object.assign(size, { width, height });
        const barred = hidden !== away;
        hidden = away;
        if (views || barred) page.rerender(drawn());
        window.dispatchEvent(new Event("resize"));
        deliver();
        vi.advanceTimersByTime(45);
      });
    const during = given.length;
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    page.unmount();
    return { during, given };
  }

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("gives the phone its turned room at once and what the steps came to once, eased, after them", () => {
    expect(rooms(PHONE, [430, 751], LEFT)).toEqual({
      during: 1,
      given: [
        [734, 208, false],
        [734, 348, true],
      ],
    });
  });

  it("gives an observed stage its room once the page is laid out in the turned window, not before", () => {
    watchResizes();
    const size = { width: 430, height: 708 };
    let given: [number, number] | null = null;
    function Probe() {
      const at = useRef<HTMLDivElement>(null);
      const { width, height } = useStageRoom(false, at);
      given = [width, height];
      return (
        <div
          ref={(el) => {
            at.current = el;
            if (!el) return;
            Object.defineProperty(el, "clientWidth", { configurable: true, get: () => size.width });
            Object.defineProperty(el, "clientHeight", { configurable: true, get: () => size.height });
          }}
        />
      );
    }
    render(<Probe />);
    // the window says it has turned while the bar still stands at the page's foot
    Object.assign(size, { width: 861, height: 301 });
    act(() => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(given).toEqual([430, 708]);
    Object.assign(size, { width: 829, height: 345 });
    resized();
    expect(given).toEqual([829, 345]);
  });

  it("does so too where the phone's view changes with the turn's first step", () => {
    const { during, given } = rooms(PHONE, [430, 751], LEFT, true);
    // the new view's guess before its stage is laid out, then the same two
    expect(given.slice(-2)).toEqual([
      [734, 208, false],
      [734, 348, true],
    ]);
    expect(given.length - during).toBe(1);
    expect(rooms(PHONE, [734, 348], UPRIGHT, true).given.slice(-2)).toEqual([
      [430, 822, false],
      [430, 751, true],
    ]);
  });

  it("moves the phone with its bar at once, also while a turn is still under way", () => {
    const steps = [[734, 208, true] as const, [690, 208] as const, [690, 212] as const];
    expect(rooms(PHONE, [430, 751], steps).given).toEqual([
      [734, 208, false],
      [690, 208, false],
      [690, 212, true],
    ]);
  });

  it("does not wait with a phone that would hang out of its room", () => {
    const steps = [700, 640, 580, 520, 460].map((h) => [430, h] as const);
    expect(rooms(PHONE, [430, 751], steps).given).toEqual([
      [430, 700, false],
      [430, 520, false],
      [430, 460, true],
    ]);
  });

  it("does the same on the way back", () => {
    const { during, given } = rooms(PHONE, [734, 348], UPRIGHT);
    expect(given).toEqual([
      [430, 368, false],
      [430, 822, false],
      [430, 751, true],
    ]);
    expect(during).toBe(2);
  });

  it("follows a computer's window at every step, and a lone change under a finger at once", () => {
    const steps = [900, 890, 880].map((w) => [w, 600] as const);
    expect(rooms(DESKTOP_LAYOUT, [910, 600], steps).during).toBe(3);
    expect(rooms(PHONE, [430, 707], [[430, 751]])).toEqual({ during: 1, given: [[430, 751, false]] });
  });

  it("knows a step from another window", () => {
    expect(isStep(win(734, 313, 3), win(734, 348, 3))).toBe(true);
    expect(isStep(win(430, 822, 3), win(430, 751, 3))).toBe(true);
    expect(isStep(win(430, 751, 3), win(734, 208, 3))).toBe(false);
    expect(isStep(win(734, 208, 3), win(734, 275, 3))).toBe(false);
    expect(isStep(win(734, 348, 3), win(734, 348, 2))).toBe(false);
  });
});
