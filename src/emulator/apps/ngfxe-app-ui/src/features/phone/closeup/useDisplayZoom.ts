// SPDX-License-Identifier: MPL-2.0
// The size of a close up's display, the keys round it staying as they are: the whole phone's sizes and ways to them
// (`../../../model/skin/size.ts`, `../stage/SizeControl.tsx`), measured for the display alone, and where it lies in its
// frame (`../../../model/skin/displayZoom.ts`). Larger than that, the frame scrolls over it as the stage does over a
// large phone, and two fingers move it. A new size keeps in the frame's middle what was there; a pinch keeps what was
// between the fingers.
//
// A scroll draws nothing of the page again: only the scene that pointers read is made anew, with the display and its
// words where they are now.

import { useCallback, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";

import { laidBoxOf } from "@ngfxe/ui-kit/frame";
import type { Hands } from "../../../model/input/latch";
import { closeUpScene, type CloseUpFacts, type CloseUpLayout } from "../../../model/skin/closeUp";
import {
  displayIn,
  displaySeen,
  heldAt,
  middleAfter,
  middleOf,
  scrollTo,
  stillMiddle,
  type DisplayIn,
  type Held,
} from "../../../model/skin/displayZoom";
import { MAX_SCALE } from "../../../model/skin/layout";
import type { Presenter } from "../../../model/skin/presenter";
import type { Scene } from "../../../model/skin/scene";
import { realWithin, sameKept, shownBetween, shownScale, type Measure } from "../../../model/skin/size";
import { standsAt, type Room } from "../../../shared/layout/room";
import { useAppStore } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import type { PhoneUi } from "../PhoneUi";
import { pinchSizes, useRealStep, useSizeGestures } from "../stage/SizeControl";
import { keptIn, type MovingPart, type Point } from "../stage/sizeMotion";
import type { StageTransition } from "../stage/StageTransition";

/** The largest and the smallest size offered, in sizes of Fit. */
const LARGEST = 4;
const SMALLEST = 0.5;
/** Layouts are in parts of a pixel: how far two places may be apart to be one, device pixels. */
const ALIKE = 0.05;

/** The display's sizes in a layout that shows it `times` its own pixels at Fit. */
function measured(times: number): Pick<Measure, "fit" | "between" | "most" | "least"> {
  // drawn a whole number of times its pixels, no smaller than it is shown (`../face/Lcd.tsx` filters it down)
  const n = Math.max(1, Math.ceil(times - 0.01));
  const small = Math.max(1, Math.floor(SMALLEST * times));
  return {
    fit: Math.max(1, Math.floor(times + 0.01)),
    ...(Math.abs(times - n) <= 0.01 ? {} : { between: { n, times: Math.floor(times * 10) / 10, exact: times } }),
    most: Math.min(MAX_SCALE, Math.ceil(LARGEST * times)),
    // the nearest by how many times it is larger or smaller
    least: SMALLEST * times > Math.sqrt(small * (small + 1)) ? small + 1 : small,
  };
}

export interface DisplayZoom {
  /** How many device pixels a pixel of the display is drawn as. */
  readonly scale: number;
  /** Whether it is as large as at Fit. */
  readonly fits: boolean;
  readonly on: DisplayIn;
  /** The scene with the display's middle in its frame's: what of the display is seen is the same wherever it is. */
  readonly scene: Scene;
  /** The frame was scrolled. */
  readonly scrolled: () => void;
}

export function useDisplayZoom({
  phone,
  presenter,
  views,
  facts,
  layout,
  room,
  whole,
  transition,
  hands,
  ui,
  area,
  board: boardRef,
  frame: frameRef,
  holder: holderRef,
  screen: screenRef,
  parts,
  tell,
}: {
  phone: PhoneSession;
  presenter: Presenter;
  views: readonly string[];
  facts: CloseUpFacts;
  layout: CloseUpLayout;
  /** The stage's room as the display lies in it, and as it was given. */
  room: Room;
  whole: Room;
  transition: StageTransition;
  hands: Hands;
  ui: PhoneUi;
  area: RefObject<HTMLElement | null>;
  /** What the layout's places are in; the frame, what a pinch moves in it, and the display's box in that. */
  board: RefObject<HTMLElement | null>;
  frame: RefObject<HTMLElement | null>;
  holder: RefObject<HTMLElement | null>;
  screen: RefObject<HTMLElement | null>;
  /** What moves as the room changes: each from its own place. */
  parts: () => MovingPart[];
  /** Told the scene at each change of it. */
  tell: (scene: Scene) => void;
}): DisplayZoom {
  const store = useAppStore();
  const { dpr } = room;
  const { display: at, room: free, arrangement } = layout;
  const { w: wide, h: high } = facts.display;
  const step = useRealStep(presenter, facts.pose, views, dpr);
  const measure = useMemo<Measure>(() => {
    const sizes = measured((at.w * dpr) / wide);
    const stands = (n: number) => (wide * n) / dpr <= free.w && (high * n) / dpr <= free.h;
    return {
      ...sizes,
      real: realWithin(step, sizes.fit, stands),
      tall: room.height > room.width,
      pose: `close-up-${arrangement}`,
    };
  }, [at.w, dpr, wide, high, free.w, free.h, step, room, arrangement]);
  useLayoutEffect(() => {
    store.getState().placeScale(measure, true);
  }, [store, measure]);

  // the size is this measure's once the store has it: until then the one of what was shown before
  const size = sameKept(phone.measure, measure) ? phone.size : "fit";
  const scale = shownScale(size, measure);
  const fits = measure.between === undefined ? scale === measure.fit : shownBetween(size, scale, measure);
  const [bar, setBar] = useState(0);
  const [corner, setCorner] = useState<Point>({ x: 0, y: 0 });
  const on = useMemo(() => {
    const own = fits ? { w: at.w, h: at.h } : { w: (wide * scale) / dpr, h: (high * scale) / dpr };
    return displayIn(free, at, own, bar, dpr, corner);
  }, [fits, at, free, wide, high, scale, dpr, bar, corner]);

  const sceneAt = useCallback(
    (scroll: Point) => closeUpScene(facts, layout, scale, dpr, displaySeen(on, scroll)),
    [facts, layout, scale, dpr, on],
  );
  // what stays where it is in the frame at the next layout, or in its `middle`: another arrangement begins with the
  // display's middle
  const held = useRef<{ in: string; at: Held; middle?: boolean } | null>(null);
  const kept = `${arrangement} ${String(measure.tall)}`;
  const scrolledTo = useCallback(
    (scroll: Point) => {
      const was = held.current?.in === kept && held.current.middle ? held.current.at : null;
      held.current = { in: kept, at: middleAfter(on, scroll, was), middle: true };
      tell(sceneAt(scroll));
    },
    [kept, on, tell, sceneAt],
  );
  const lay = useCallback(() => {
    const el = frameRef.current;
    if (el === null) return;
    const was = held.current?.in === kept ? held.current : { at: middleOf(on), middle: true };
    const to = scrollTo(on, was.middle ? stillMiddle(on, was.at) : was.at);
    el.scrollLeft = to.x;
    el.scrollTop = to.y;
    scrolledTo(to);
  }, [frameRef, on, kept, scrolledTo]);
  useLayoutEffect(() => {
    const el = frameRef.current;
    if (el === null) return;
    if (on.larger.x || on.larger.y)
      setBar(on.larger.y ? el.offsetWidth - el.clientWidth : el.offsetHeight - el.clientHeight);
    // the board's, for the frame may still be on its way to its place
    const { left, top } = laidBoxOf(boardRef.current) ?? { left: 0, top: 0 };
    const part = (v: number) => v - Math.round(v * dpr) / dpr;
    const own = { x: part(left), y: part(top) };
    setCorner((was) => (Math.max(Math.abs(was.x - own.x), Math.abs(was.y - own.y)) * dpr < ALIKE ? was : own));
    lay();
  }, [boardRef, frameRef, on, dpr, lay]);
  // (the bar's end of the page is laid out before the room it leaves is known: the ease is into the last of the two)
  useLayoutEffect(() => {
    if (standsAt(area.current, whole)) transition.after();
  }, [transition, area, whole, on, lay]);
  const scrolled = useCallback(() => {
    const el = frameRef.current;
    if (el !== null) scrolledTo({ x: el.scrollLeft, y: el.scrollTop });
  }, [frameRef, scrolledTo]);

  // two fingers: what is between them goes with them; `home`, the middle the display has at Fit, in its frame
  const home = { x: at.x + at.w / 2 - free.x, y: at.y + at.h / 2 - free.y };
  const latest = useRef({ on, home, kept, lay });
  useLayoutEffect(() => {
    latest.current = { on, home, kept, lay };
  });
  useLayoutEffect(() => {
    const { motion } = transition;
    const inFrame = (p: Point): Point => {
      const box = laidBoxOf(frameRef.current);
      return box === undefined ? p : { x: p.x - box.left, y: p.y - box.top };
    };
    let from: Held | null = null;
    motion.attach(screenRef.current, holderRef.current, undefined, parts, {
      takes(mid) {
        const el = frameRef.current;
        if (el === null) return null;
        const { on } = latest.current;
        from = heldAt(on, { x: el.scrollLeft, y: el.scrollTop }, inFrame(mid));
        return { x: from.u * on.at.w, y: from.v * on.at.h };
      },
      moved(mid, k) {
        if (from === null) return { x: 0, y: 0 };
        const now = inFrame(mid);
        const by = { x: now.x - from.x, y: now.y - from.y };
        if (k !== null) {
          const { on, home } = latest.current;
          const across = { at: from.x - from.u * on.at.w, long: on.at.w };
          const down = { at: from.y - from.v * on.at.h, long: on.at.h };
          by.x = keptIn(across, { at: 0, long: on.pane.w }, home.x, from.x, k, by.x);
          by.y = keptIn(down, { at: 0, long: on.pane.h }, home.y, from.y, k, by.y);
        }
        held.current = { in: latest.current.kept, at: { ...from, x: from.x + by.x, y: from.y + by.y } };
        return by;
      },
      lays() {
        latest.current.lay();
      },
    });
    return () => {
      motion.attach(null);
    };
  }, [transition, frameRef, holderRef, screenRef, parts]);
  const stepSize = useCallback(
    (dir: 1 | -1) => {
      store.getState().runCommand(dir > 0 ? "zoom-in" : "zoom-out");
    },
    [store],
  );
  useSizeGestures(area, stepSize, hands, ui, transition.motion, pinchSizes(phone), frameRef);

  const scene = useMemo(() => sceneAt(scrollTo(on, middleOf(on))), [sceneAt, on]);
  return { scale, fits, on, scene, scrolled };
}
