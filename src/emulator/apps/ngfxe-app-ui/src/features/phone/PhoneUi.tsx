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
// A key in the menu (a connector, a key the face has no place for) is in a scrolling list, so a finger there follows
// the kit's rule (`@ngfxe/ui-kit/tap`'s `FingerPress`): held once still a moment, a tap if lifted sooner, nothing if it
// moved or the browser scrolled.

import { createContext, useContext, useEffect, useMemo, type MouseEvent, type PointerEvent } from "react";

import { byFinger, FingerPress, HOLD_AFTER_MS } from "@ngfxe/ui-kit/tap";
import type { Core } from "../../core/types";

export interface PhoneUi {
  canvas: HTMLCanvasElement;
  focusStage: () => void;
  hover: (key: number | null) => void;
  /** The keys the pointers hold, as last drawn. */
  held: ReadonlySet<number>;
  /** The key a pointer (`pointerId`) holds now, read at the event, not the render; null: none. */
  holding: (pointer: number) => number | null;
  pointers: () => ReadonlyMap<number, number>;
  /** A pointer took a key, or let go of the one it held (null). */
  setHeld: (pointer: number, key: number | null) => void;
  /** The key a finger at a page point (client pixels) presses by the touch areas (`contact`: the contact's half size,
   *  CSS pixels, 0 unknown), or null (the ground, a screen, a move); where the areas find none but the finger's element
   *  is a key's (`target`), that key. */
  keyAt: (x: number, y: number, contact: number, target?: EventTarget | null) => number | null;
  /** A key's kind: a connector's plug key is one press. */
  plug: (key: number) => boolean;
  /** A tick for a finger's press, where the device has one and it is wanted (inside the finger's down). */
  tick: () => void;
  /** A finger's tap ticks as it lifts (an iPhone's switch, `./stage/TapArea.tsx`): its down is not prevented, so the
   *  browser's tap gives its click. */
  lift: boolean;
}

export const PhoneUiContext = createContext<PhoneUi | null>(null);

export function usePhoneUi(): PhoneUi {
  const ui = useContext(PhoneUiContext);
  if (!ui) throw new Error("no PhoneUiContext above");
  return ui;
}

/** A tap's hold, ms of machine time (a key activated without a pointer). */
export const TAP_MS = 150;

/** A pointer lets go of the key it holds, if any, naming the key to the core. */
function letGo(core: Core, ui: PhoneUi, pointer: number): void {
  const key = ui.holding(pointer);
  if (key === null) return;
  ui.setHeld(pointer, null);
  core.pressKey(key, false);
}

/** Every pointer lets go of its key (the scene's presenter gone, a pinch begun): one release per pointer. */
export function letGoAll(core: Core, ui: PhoneUi): void {
  for (const pointer of [...ui.pointers().keys()]) letGo(core, ui, pointer);
}

/** A pointer's press of `key`, captured by its element until that pointer lets go; its down prevented unless `keep` (a
 *  finger whose tap's click ticks). */
function press(core: Core, ui: PhoneUi, e: PointerEvent, key: number, keep = false): void {
  if (!keep) e.preventDefault();
  ui.focusStage();
  try {
    e.currentTarget.setPointerCapture(e.pointerId);
  } catch {
    // an element that cannot capture: its own pointerup still lets go
  }
  // a pointer holds one key: one whose release never came lets go first
  letGo(core, ui, e.pointerId);
  ui.setHeld(e.pointerId, key);
  core.pressKey(key, true);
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

/** The stage area's finger handlers (on the phone, and the ground round it where the side keys reach out): a down no
 *  key took (`holdHandlers` leaves fingers to the stage) and no pinch keeps (`./stage/SizeControl.tsx`) presses the key
 *  its touch area gives, released by that finger; the stage's own controls keep theirs; no browser menu over the stage.
 */
function stageTouch(core: Core, ui: PhoneUi) {
  const release = (e: PointerEvent) => {
    if (e.pointerType === "touch") letGo(core, ui, e.pointerId);
  };
  return {
    onPointerDown(e: PointerEvent) {
      if (e.pointerType !== "touch" || e.button !== 0) return;
      const el = e.target instanceof Element ? e.target : null;
      if (el && !el.closest("[data-phone-keys]") && el.closest(CONTROLS)) return;
      const key = ui.keyAt(e.clientX, e.clientY, contactOf(e), e.target);
      if (key === null) return;
      press(core, ui, e, key, ui.lift);
      if (!ui.plug(key)) ui.tick();
    },
    onPointerUp: release,
    onPointerCancel: release,
    onLostPointerCapture: release,
    onContextMenu(e: MouseEvent) {
      e.preventDefault();
    },
  };
}

/** The phone box's finger handlers (`stageTouch`), made again only when the core or the view's parts change; also
 *  offers the view's touch areas to the test drivers (`fingerKeyAt`) while it is shown. */
export function useStageTouch(core: Core, ui: PhoneUi) {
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
function menuFinger(core: Core, ui: PhoneUi, key: number, plug: boolean, pointer: number): FingerPress {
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
 *  there is the box's, `stageTouch`); in the menu the mouse's at its press and a finger's by the kit's rule
 *  (`menuFinger`). */
export function holdHandlers(core: Core, ui: PhoneUi, key: number, plug: boolean) {
  const release = (e: PointerEvent) => {
    if (ui.holding(e.pointerId) !== key) return;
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
      if (e.detail === 0) core.command({ cmd: "hold", key, ms: plug ? 0 : TAP_MS });
    },
    onContextMenu(e: MouseEvent) {
      e.preventDefault();
    },
  };
}
