// SPDX-License-Identifier: MPL-2.0
// What a computer's mouse wheel and its F6 key do before a phone held sideways. The wheel over its display is its up
// and down keys, a press a notch; over one that is larger than its frame it scrolls that. F6, as in other programs of
// several parts, takes the keyboard from the phone, which keeps Tab for itself, to the app's bars, and back, in a window
// of any width; with Shift to the phone's keys on the page, and back. Who presses Tab a second time in a row is told so
// once: a person who gets about by it is in the phone with no way out that they know.

import { useEffect, useRef, type RefObject } from "react";
import { flushSync } from "react-dom";

import { atSwipeEdge, laidBoxOf, laidPointOf } from "@ngfxe/ui-kit/frame";
import { overlayOpen } from "@ngfxe/ui-kit/overlay";
import { isModifier } from "../../../model/input/keyRoute";
import type { Hands } from "../../../model/input/latch";
import type { CloseUpFacts } from "../../../model/skin/closeUp";
import { capOf } from "../../../model/skin/keycaps";
import { useAppStore } from "../../../store/context";
import { seenScreen } from "../stage/stageGeometry";

/** A notch of the wheel, CSS pixels; a press and the pause after it, ms; and how many may still be due. */
const NOTCH = 100;
const HOLD = 60;
const PAUSE = 50;
const DUE = 4;

export function useWheelKeys(
  area: RefObject<HTMLElement | null>,
  box: RefObject<HTMLElement | null>,
  facts: CloseUpFacts | null,
  hands: Hands,
): void {
  useEffect(() => {
    if (facts === null) return;
    const at = (p: "up" | "down") => facts.arrows[p === "up" ? 1 : 2] ?? facts.nav.find((n) => n.at === p)?.key;
    const [up, down] = [at("up"), at("down")];
    let rolled = 0;
    let due = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let held: number | undefined;
    const next = () => {
      const key = due < 0 ? up : down;
      if (due === 0 || key === undefined) {
        timer = undefined;
        return;
      }
      due -= Math.sign(due);
      held = key;
      hands.pressKey(key, true);
      timer = setTimeout(() => {
        held = undefined;
        hands.pressKey(key, false);
        timer = setTimeout(next, PAUSE);
      }, HOLD);
    };
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.deltaY === 0 || !(e.target instanceof Node) || area.current?.contains(e.target) !== true)
        return;
      const lcd = laidBoxOf(seenScreen(box.current));
      const { x, y } = laidPointOf(e);
      if (lcd === undefined || x < lcd.left || x > lcd.right || y < lcd.top || y > lcd.bottom) return;
      const frame = e.target instanceof Element ? e.target.closest("[data-phone-scroll]") : null;
      if (frame === null || frame.scrollHeight > frame.clientHeight) return;
      e.preventDefault();
      const px = e.deltaMode === 0 ? e.deltaY : Math.sign(e.deltaY) * NOTCH;
      if (Math.sign(px) !== Math.sign(rolled)) rolled = 0;
      rolled += px;
      const n = Math.trunc(rolled / NOTCH);
      if (n === 0) return;
      rolled -= n * NOTCH;
      due = Math.max(-DUE, Math.min(DUE, Math.sign(due) === Math.sign(n) ? due + n : n));
      if (timer === undefined) next();
    };
    // on the window: the stage's area is another element in each view
    window.addEventListener("wheel", wheel, { passive: false });
    return () => {
      window.removeEventListener("wheel", wheel);
      clearTimeout(timer);
      if (held !== undefined) hands.pressKey(held, false);
    };
  }, [area, box, facts, hands]);
}

/** What of the page takes a tap of its own at the window's edge. */
const TAPPED = "button, a[href], input, select, textarea, label, [role=dialog]";

/** While a phone held sideways lies on a phone's screen (`on`): a touch on it that begins where a browser's swipe back
 *  does is the phone's alone. The page's lowest keys lie along that edge of the glass where the page lies turned, and a
 *  thumb that slid up from them left the phone for the page before. */
export function useNoSwipeBack(on: boolean): void {
  useEffect(() => {
    if (!on) return;
    const start = (e: TouchEvent) => {
      const touch = e.changedTouches[0];
      if (touch === undefined || !e.cancelable || !atSwipeEdge(touch)) return;
      if (e.target instanceof Element && e.target.closest(TAPPED) !== null) return;
      e.preventDefault();
    };
    document.addEventListener("touchstart", start, { passive: false });
    return () => {
      document.removeEventListener("touchstart", start);
    };
  }, [on]);
}

/** A control of the app's bars: the one over the stage, or on a page without that the one beside or under it. */
const IN_BARS = "[data-bars] :is(a[href], button:not(:disabled))";
/** A key of the phone's on the page that takes the keyboard. */
const PAGE_KEY = "[data-phone-keys] [data-key][tabindex='0']";

/** The first element for `selector` that can have the keyboard: what is put away can't. */
const firstOf = (selector: string) =>
  [...document.querySelectorAll<HTMLElement>(selector)].find((el) => el.closest("[inert]") === null);

export function useF6(
  on: boolean,
  box: RefObject<HTMLElement | null>,
  showBars: (() => void) | null,
  focusStage: () => void,
): void {
  const store = useAppStore();
  const show = useRef(showBars);
  useEffect(() => {
    show.current = showBars;
  });
  /** The line about Tab, by its notice's number; none: not said yet. */
  const told = useRef<number | undefined>(undefined);
  const tabs = useRef(0);
  useEffect(() => {
    if (!on) return;
    const key = (e: KeyboardEvent) => {
      const phone = box.current;
      if (phone === null || overlayOpen()) return;
      const at = document.activeElement;
      const typing = at === phone || at === document.body;
      // the phone took the Tab (`app/keyListeners.ts`, before this); Shift held for it comes between two of them
      if (e.code === "Tab" && typing && e.defaultPrevented) tabs.current += e.repeat ? 0 : 1;
      else if (!isModifier(e.code)) tabs.current = 0;
      if (tabs.current === 2 && told.current === undefined) {
        store.getState().showNotice({ text: `Tab goes to the phone. ${capOf("F6").text} leaves it.`, error: false });
        told.current = store.getState().notice?.id;
      }
      if (e.code !== "F6" || e.ctrlKey || e.altKey || e.metaKey) return;
      e.preventDefault();
      if (e.repeat) return;
      if (told.current !== undefined) store.getState().clearNotice(told.current);
      const inKeys = !typing && at?.closest("[data-phone-keys]") != null;
      const onPage = e.shiftKey && !inKeys ? firstOf(PAGE_KEY) : undefined;
      if (onPage !== undefined) onPage.focus();
      else if (typing || (inKeys && !e.shiftKey)) {
        // bars that are away take no focus before they are back
        flushSync(() => {
          show.current?.();
        });
        firstOf(IN_BARS)?.focus();
      } else focusStage();
    };
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("keydown", key, true);
    };
  }, [on, box, focusStage, store]);
}
