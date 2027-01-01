// SPDX-License-Identifier: MPL-2.0
// What the phone view's parts share: the screen's canvas (one per session, which the core draws on, so it moves between
// the drawn phone and the picture rather than being made again), the stage's focus, the key under the pointer (the hint
// line's) and the keys the pointers hold (shown down at once, before the machine reports).
//
// Press and hold (`ngfxe_app_model::input`): a press holds a key until the button comes up, even dragged off; a
// finger's long touch holds it too (no menu, no scrolling). Every pointer holds its own key (by `pointerId`): two
// fingers, or a finger and the mouse, hold two keys, each released by its own pointer's up, cancel or lost capture. The
// core gets one press and one release per pointer, the release naming its key, so a key two pointers hold stays down
// until both let go. A key activated from the keyboard or by assistive technology is a tap, held briefly in machine
// time (a connector: one press, which plugs in or out).
//
// A finger is the stage's (`stageTouch`): the phone's box takes its down before any key and presses the key its touch
// area gives (`../../model/skin/touch.ts`: outlines grown, the nearest key where they meet, the side keys reaching
// out), with a tick where the device has one and it is wanted (`../../store/feel.ts`): Android's vibration at once, an
// iPhone's switch as the finger lifts (there the down is left to the browser, `lift`, whose click the tick needs). The
// mouse keeps each key's exact outline (`holdHandlers`). However short the press, the core holds it the least the phone
// reads.
//
// The navigation key is one pad or one stick on most phones, and a pointer on it rocks it (`Rock`,
// `../../model/input/rock.ts`; where it came down: `../../model/skin/nav.ts`), a finger and the mouse alike, unless the
// person switched that off: it holds the direction it moves to, on to the next without lifting, a tick at each. The
// stage follows it wherever it goes, and one pointer rocks at a time. A pinch, a lost pointer, a window without the
// focus, a hidden page and the scene's end let go of its key and end it: that finger presses nothing more until it
// comes down again.
//
// On a display that takes touch a pointer is the pen (`Pen`, `../../model/input/pen.ts`), whatever key's area reaches in
// there: a finger and the mouse alike, one at a time, lifted wherever a pointer's key is let go. A word there that is a
// key is pressed by a finger that rests or lifts on it (`WordPress`, `../../model/input/word.ts`): two fingers on a
// display change its size.
//
// A key in the menu (a connector, a key the face has no place for) is in a scrolling list, so a finger there follows
// the kit's rule (`@ngfxe/ui-kit/tap`'s `FingerPress`): held once still a moment, a tap if lifted sooner, nothing if it
// moved or the browser scrolled.

import { createContext, useContext, useEffect, useMemo, useRef, type MouseEvent, type PointerEvent } from "react";

import { byFinger, byNoPointer, FingerPress, HOLD_AFTER_MS } from "@ngfxe/ui-kit/tap";
import { laidPointOf } from "@ngfxe/ui-kit/frame";
import type { Hands } from "../../model/input/latch";
import type { Moment } from "../../model/input/aim";
import type { Pen, PenPlace } from "../../model/input/pen";
import { Rock, type RockActions } from "../../model/input/rock";
import { WordPress } from "../../model/input/word";
import type { NavDown } from "../../model/skin/nav";
import type { SteadyStatus } from "../../model/status/pulse";
import { keyDown } from "../../model/status/status";
import { useAppStore } from "../../store/context";

export interface PhoneUi {
  canvas: HTMLCanvasElement;
  /** Says whether the screen is shown smaller than it is drawn, and so filtered (`./face/Lcd.tsx`). */
  setFiltered: (on: boolean) => void;
  focusStage: () => void;
  /** A stage has come. The page's first takes the keyboard; one in the place of another takes it where nothing else has
   *  it: a bar's button that changed the stage by the keyboard keeps it. */
  stageCame: () => void;
  /** Where the keyboard goes as a window over the phone closes: to the phone; where the menu's sheet stands open over the
   *  phone, to its row that opened the window. */
  focusBack: () => void;
  hover: (key: number | null) => void;
  /** The keys the pointers hold, as last drawn. */
  held: ReadonlySet<number>;
  /** The key a pointer (`pointerId`) holds now, read at the event, not the render; null: none. */
  holding: (pointer: number) => number | null;
  pointers: () => ReadonlyMap<number, number>;
  /** A pointer took a key, or let go of the one it held (null); `place`: where on the page it pressed it
   *  (`placeOf`). */
  setHeld: (pointer: number, key: number | null, place?: string) => void;
  /** Where the keys a pointer pressed at a place of their own were pressed, until the phone has let go of them. */
  pressedAt: ReadonlyMap<number, string>;
  /** The key a finger at a page point (client pixels) presses by the touch areas (`contact`: the contact's half size,
   *  CSS pixels, 0 unknown), or null (the ground, a screen, a move); where the areas find none but the finger's element
   *  is a key's (`target`), that key. */
  keyAt: (x: number, y: number, contact: number, target?: EventTarget | null) => number | null;
  /** Where a pointer at a page point comes down on the navigation key that rocks (`contact` as for `keyAt`, null for
   *  the mouse, which has the outlines alone); null: elsewhere, or the phone has none, or it is switched off. */
  navAt: (x: number, y: number, contact: number | null, target?: EventTarget | null) => NavDown | null;
  /** Where a pointer at a page point is on a display that takes touch, or null; `on`: the display the pen is on, its
   *  place there wherever the pointer is. */
  penAt: (x: number, y: number, on?: number) => PenPlace | null;
  /** The pen on such a display. */
  pen: Pen;
  /** Whether a finger there aims before the pen touches ("Precise pen"). */
  aims: () => boolean;
  /** The pointers rocking the navigation key now, and the fingers on a word of the display. */
  rocks: Map<number, Rock | WordPress>;
  /** Where the keys go: the core, past the keys kept for the next one (`../../model/input/latch.ts`). */
  hands: Hands;
  /** The keys such a pointer decides alone, as last drawn (`isShownDown`): the navigation key's while one rocks it. */
  rocked: ReadonlySet<number>;
  setRocked: (keys: readonly number[]) => void;
  /** The key a finger rests on that is not held yet (`../../model/input/rock.ts`: the navigation key's middle), which
   *  a close up lights at once; null: none. */
  awaited: number | null;
  setAwaited: (key: number | null) => void;
  /** Shows a key down for a moment: a tap's, pressed and let go at once. */
  flash: (key: number) => void;
  /** A key's kind: a connector's plug key is one press. */
  plug: (key: number) => boolean;
  /** A tick for a finger's press, where the device has one and it is wanted (inside the finger's down). */
  tick: () => void;
  /** A finger's tap ticks as it lifts (an iPhone's switch, `./stage/TapArea.tsx`): its down is not prevented, so the
   *  browser's tap gives its click. */
  lift: boolean;
  /** What of this does not change with each press. */
  acts: PhoneActs;
}

/** The same without what the pointers hold now: one object for as long as the phone and its keys are the same, so a key
 *  drawn from it alone is drawn again only for a change of its own. */
export type PhoneActs = Omit<PhoneUi, "held" | "rocked" | "awaited" | "pressedAt" | "acts">;

export const PhoneUiContext = createContext<PhoneUi | null>(null);

export function usePhoneUi(): PhoneUi {
  const ui = useContext(PhoneUiContext);
  if (!ui) throw new Error("no PhoneUiContext above");
  return ui;
}

/** Whether a key is drawn down: a pointer holds it, or the machine has it down. The navigation key's under a pointer
 *  that rocks it are the pointer's alone: the machine lets go of the last direction a moment later (much later on a
 *  slow phone), and two would show down.
 *
 *  A key may stand at more than one place of the page: on the phone's picture and at the page's button beside it. Only
 *  the place that is pressed shows it, never its twin: `place`, this one's name (its element's `data-place`). A key
 *  pressed at no place, by the computer's keyboard, is shown at each. */
export function isShownDown(
  ui: Pick<PhoneUi, "held" | "rocked" | "pressedAt">,
  status: SteadyStatus,
  key: number,
  place = "",
): boolean {
  if (!ui.held.has(key) && (!keyDown(status, key) || ui.rocked.has(key))) return false;
  const at = ui.pressedAt.get(key);
  return at === undefined || at === place;
}

/** The place a pointer's target is a key at; undefined: a key's only one, or beside a key. */
const placeOf = (target: EventTarget | null): string | undefined => {
  const el = target instanceof Element ? target.closest("[data-phone-keys] [data-key]") : null;
  return el?.getAttribute("data-place") ?? undefined;
};

/** A tap's hold, ms of machine time (a key activated without a pointer). */
export const TAP_MS = 150;

/** A pointer lets go of the key it holds, if any, naming the key to the core. */
function letGo(core: Hands, ui: PhoneActs, pointer: number): void {
  const key = ui.holding(pointer);
  if (key === null) return;
  ui.setHeld(pointer, null);
  core.pressKey(key, false);
}

/** Every pointer on the navigation key lets go of it, and rocks it no more until it comes down again. */
function endRocks(ui: PhoneActs): void {
  if (ui.rocks.size === 0) return;
  for (const rock of ui.rocks.values()) rock.cancel();
  ui.rocks.clear();
  ui.setAwaited(null);
  ui.setRocked([]);
}

/** Every pointer lets go of its key (the scene's presenter gone, a pinch begun): one release per pointer; and the pen
 *  lifts. */
export function letGoAll(core: Hands, ui: PhoneActs): void {
  endRocks(ui);
  ui.pen.lift();
  for (const pointer of [...ui.pointers().keys()]) letGo(core, ui, pointer);
}

/** A pointer's down taken by the phone: captured by its element until that pointer lets go; prevented unless `keep` (a
 *  finger whose tap's click ticks). */
function take(core: Hands, ui: PhoneActs, e: PointerEvent, keep: boolean): void {
  if (!keep) e.preventDefault();
  ui.focusStage();
  try {
    e.currentTarget.setPointerCapture(e.pointerId);
  } catch {
    // an element that cannot capture: its own pointerup still lets go
  }
  // a pointer holds one key: one whose release never came lets go first
  letGo(core, ui, e.pointerId);
}

/** A pointer's press of `key` until it lets go. */
function press(core: Hands, ui: PhoneActs, e: PointerEvent, key: number, keep = false): void {
  take(core, ui, e, keep);
  ui.setHeld(e.pointerId, key, placeOf(e.target));
  core.pressKey(key, true);
}

/** What a rock of `pointer`, or its finger on a word, does with the keys. */
function rockActs(core: Hands, ui: PhoneActs, pointer: number, finger: boolean): RockActions {
  const tick = () => {
    if (finger) ui.tick();
  };
  return {
    hold(key) {
      ui.setAwaited(null);
      ui.setHeld(pointer, key);
      core.pressKey(key, true);
      tick();
    },
    release() {
      letGo(core, ui, pointer);
    },
    tap(key) {
      // the core holds it the least the phone reads
      core.pressKey(key, true);
      core.pressKey(key, false);
      ui.flash(key);
      tick();
    },
  };
}

/** A finger comes down on a word of the display that is `key`, lit from here on. */
function beginWord(core: Hands, ui: PhoneActs, e: PointerEvent, key: number): void {
  take(core, ui, e, ui.lift);
  ui.rocks.get(e.pointerId)?.cancel();
  ui.rocks.set(e.pointerId, new WordPress(key, laidPointOf(e), rockActs(core, ui, e.pointerId, true)));
  ui.setAwaited(key);
}

/** A pointer comes down on the navigation key (`nav`) and rocks it until it lifts, a finger with a tick at each press.
 *  Another that comes down on the key meanwhile presses nothing. */
function beginRock(core: Hands, ui: PhoneActs, e: PointerEvent, nav: NavDown): void {
  const finger = e.pointerType === "touch";
  const pointer = e.pointerId;
  take(core, ui, e, finger && ui.lift);
  // the first pointer of its kind to be down: one still rocking lifted unseen
  if (e.isPrimary) endRocks(ui);
  ui.rocks.get(pointer)?.cancel();
  ui.rocks.delete(pointer);
  if ([...ui.rocks.values()].some((rock) => rock instanceof Rock)) return;
  const rock = new Rock(
    nav.keys,
    { ...laidPointOf(e), key: nav.key, wait: nav.wait },
    rockActs(core, ui, pointer, finger),
  );
  ui.rocks.set(pointer, rock);
  if (nav.key !== null && nav.wait > 0) ui.setAwaited(nav.key);
  ui.setRocked([...Object.values(nav.keys), ...(nav.key === null ? [] : [nav.key])]);
}

/** The finger's half size the browser reports (CSS pixels; 0 where it says none). */
function contactOf(e: PointerEvent): number {
  const w = Number.isFinite(e.width) ? e.width : 0;
  const h = Number.isFinite(e.height) ? e.height : 0;
  return Math.max(0, Math.min(w, h) / 2);
}

/** A finger on the stage area's own controls (the size control, the panel, a menu) is theirs, never a key's. */
const CONTROLS =
  "button, a, input, select, textarea, [role='menu'], [role='menuitem'], [role='group'], [role='dialog']";

/** A word of the phone's display that is a key. */
export const WORD = "[data-look='word']";

/** Where a pointer comes down on the navigation key that rocks, or null (`PhoneUi.navAt`). */
function navOf(ui: PhoneActs, e: PointerEvent): NavDown | null {
  const { x, y } = laidPointOf(e);
  return ui.navAt(x, y, e.pointerType === "touch" ? contactOf(e) : null, e.target);
}

/** Where and when a pointer is, for the pen. */
const momentOf = (e: PointerEvent): Moment => ({ ...laidPointOf(e), ms: e.timeStamp });

/** The pen goes to where its pointer is, kept on its display, or lifts there. */
function penMoves(ui: PhoneActs, e: PointerEvent, how: "move" | "up"): void {
  const now = momentOf(e);
  const at = ui.pen.display === null ? null : ui.penAt(now.x, now.y, ui.pen.display);
  if (at !== null) ui.pen[how](at, now);
}

/** The stage area's handlers: a finger's (on the phone, and the ground round it where the side keys reach out), whose
 *  down no key took (`holdHandlers` leaves fingers to the stage) and no pinch keeps (`./stage/SizeControl.tsx`): it
 *  presses the key its touch area gives, released by that finger; and any pointer's that rocks the navigation key or is
 *  the pen, from its down on. The stage's own controls keep theirs; no browser menu over the stage. */
function stageTouch(core: Hands, ui: PhoneActs) {
  /** The pointer is gone without a lift. */
  const lost = (e: PointerEvent) => {
    if (ui.pen.is(e.pointerId)) ui.pen.lift();
    const rock = ui.rocks.get(e.pointerId);
    if (rock !== undefined) {
      rock.cancel();
      ui.rocks.delete(e.pointerId);
      ui.setAwaited(null);
      ui.setRocked([]);
      if (e.pointerType !== "touch") ui.hover(null);
    }
    if (e.pointerType === "touch") letGo(core, ui, e.pointerId);
  };
  return {
    onPointerDown(e: PointerEvent) {
      if (e.button !== 0) return;
      const el = e.target instanceof Element ? e.target : null;
      if (el && !el.closest("[data-phone-keys]") && el.closest(CONTROLS)) return;
      const { x, y } = laidPointOf(e);
      const at = ui.penAt(x, y);
      if (at !== null) {
        take(core, ui, e, false);
        const finger = e.pointerType === "touch" ? momentOf(e) : null;
        if (finger !== null && ui.aims()) ui.pen.aim(e.pointerId, at, finger, ui.tick);
        else ui.pen.put(e.pointerId, at, finger);
        return;
      }
      const nav = navOf(ui, e);
      if (nav !== null) {
        beginRock(core, ui, e, nav);
        return;
      }
      if (e.pointerType !== "touch") return;
      const key = ui.keyAt(x, y, contactOf(e), e.target);
      if (key === null) return;
      if (el?.closest(WORD) != null) {
        beginWord(core, ui, e, key);
        return;
      }
      press(core, ui, e, key, ui.lift);
      if (!ui.plug(key)) ui.tick();
    },
    onPointerMove(e: PointerEvent) {
      const rock = ui.rocks.get(e.pointerId);
      const pen = ui.pen.is(e.pointerId);
      if (rock === undefined && !pen) return;
      // a mouse whose button came up where the page did not see it
      if (e.pointerType === "mouse" && e.buttons === 0) {
        lost(e);
        return;
      }
      if (pen) {
        penMoves(ui, e, "move");
        return;
      }
      const at = laidPointOf(e);
      rock?.move(at.x, at.y);
      // the stage has the pointer, so no key says it is under it: the one held is the hint line's
      if (e.pointerType !== "touch") ui.hover(ui.holding(e.pointerId));
    },
    onPointerUp(e: PointerEvent) {
      const at = laidPointOf(e);
      ui.rocks.get(e.pointerId)?.up(at.x, at.y);
      if (ui.pen.is(e.pointerId)) penMoves(ui, e, "up");
      lost(e);
    },
    onPointerCancel: lost,
    onLostPointerCapture: lost,
    onContextMenu(e: MouseEvent) {
      e.preventDefault();
    },
  };
}

/** The phone box's handlers (`stageTouch`), made again only when the core or the view's parts change; also offers the
 *  view's touch areas to the test drivers (`fingerKeyAt`) while it is shown, and lets go of every pointer's key when the
 *  window loses the focus, the page is hidden or the browser is about to ask for the camera or the microphone: the lift
 *  may never come to the page. */
export function useStageTouch(core: Hands, ui: PhoneActs) {
  const store = useAppStore();
  const latest = useRef(ui);
  useEffect(() => {
    latest.current = ui;
  });
  useEffect(() => {
    const end = () => {
      letGoAll(core, latest.current);
    };
    const hidden = () => {
      if (document.hidden) end();
    };
    window.addEventListener("blur", end);
    document.addEventListener("visibilitychange", hidden);
    const asked = store.subscribe((s, was) => {
      if (s.questions !== was.questions) end();
    });
    return () => {
      asked();
      window.removeEventListener("blur", end);
      document.removeEventListener("visibilitychange", hidden);
      end();
    };
  }, [core, store]);
  useEffect(() => {
    const at = ui.keyAt;
    finger = at;
    return () => {
      if (finger === at) finger = null;
    };
  }, [ui]);
  return useMemo(() => stageTouch(core, ui), [core, ui]);
}

/** The touch areas of the phone view shown, for the test drivers' hook. */
let finger: PhoneUi["keyAt"] | null = null;

/** The key a finger at a page point (client pixels) presses in the phone view shown (`window.__ngfxe.touch`); null:
 *  none, or no phone shown. */
export function fingerKeyAt(x: number, y: number, contact: number): number | null {
  return finger ? finger(x, y, contact) : null;
}

/** The fingers on the menu's keys now, by element (each a `FingerPress`, kept across a render between down and lift).
 */
const menuFingers = new WeakMap<Element, FingerPress>();

/** A finger's gesture on a menu key by the kit's rule: held once still, a tap if lifted sooner, nothing if it scrolled.
 */
function menuFinger(core: Hands, ui: PhoneActs, key: number, plug: boolean, pointer: number): FingerPress {
  return new FingerPress(
    {
      press() {
        letGo(core, ui, pointer);
        ui.setHeld(pointer, key);
        core.pressKey(key, true);
        ui.tick();
      },
      release() {
        letGo(core, ui, pointer);
      },
      tap() {
        core.command({ cmd: "hold", key, ms: plug ? 0 : TAP_MS });
        if (!plug) ui.tick();
      },
    },
    // a plug is one press: a tap, or nothing
    plug ? Infinity : HOLD_AFTER_MS,
  );
}

/** The pointer and click handlers that press and hold `key`, one key per pointer: on the phone the mouse's (a finger
 *  there is the box's, `stageTouch`, and so is the mouse on a navigation key that rocks); in the menu the mouse's at its
 *  press and a finger's by the kit's rule (`menuFinger`). */
export function holdHandlers(core: Hands, ui: PhoneActs, key: number, plug: boolean) {
  const release = (e: PointerEvent) => {
    if (ui.rocks.has(e.pointerId) || ui.holding(e.pointerId) !== key) return;
    letGo(core, ui, e.pointerId);
  };
  /** The finger's gesture on this key's element, if under way. */
  const fingerOn = (e: PointerEvent) => menuFingers.get(e.currentTarget);
  return {
    onPointerDown(e: PointerEvent) {
      if (e.button !== 0) return;
      // a finger on the phone is its box's (`stageTouch`); on the menu's keys the kit's rule's
      const onPhone = e.currentTarget instanceof Element && e.currentTarget.closest("[data-phone-keys]") !== null;
      if (e.pointerType === "touch" && onPhone) return;
      if (byFinger(e) && !onPhone) {
        const f = menuFinger(core, ui, key, plug, e.pointerId);
        menuFingers.set(e.currentTarget, f);
        f.down(e);
        return;
      }
      if (onPhone && navOf(ui, e) !== null) return;
      press(core, ui, e, key);
    },
    onPointerMove(e: PointerEvent) {
      fingerOn(e)?.move(e);
    },
    onPointerUp(e: PointerEvent) {
      const f = fingerOn(e);
      if (f) {
        menuFingers.delete(e.currentTarget);
        f.up(e);
        return;
      }
      release(e);
    },
    onPointerCancel(e: PointerEvent) {
      const f = fingerOn(e);
      if (f) {
        menuFingers.delete(e.currentTarget);
        f.cancel(e);
        return;
      }
      release(e);
    },
    onLostPointerCapture: release,
    onPointerEnter() {
      ui.hover(key);
    },
    onPointerLeave() {
      ui.hover(null);
    },
    onClick(e: MouseEvent) {
      // a pointer's click was its pointerdown and pointerup; a click with no pointer is the keyboard's or a screen
      // reader's
      if (byNoPointer(e)) core.command({ cmd: "hold", key, ms: plug ? 0 : TAP_MS });
    },
    onContextMenu(e: MouseEvent) {
      e.preventDefault();
    },
  };
}
