// SPDX-License-Identifier: MPL-2.0
// What a computer's mouse wheel and its F6 key do before a phone held sideways. The wheel over its display is its up
// and down keys, a press a notch. F6, as in other programs of several parts, takes the keyboard from the phone, which
// keeps Tab for itself, to the keys on the page, then to the app's bars, then back.

import { useEffect, useRef, type RefObject } from "react";

import { atSwipeEdge, laidBoxOf, laidPointOf } from "@ngfxe/ui-kit/frame";
import { overlayOpen } from "@ngfxe/ui-kit/overlay";
import type { Hands } from "../../../model/input/latch";
import type { CloseUpFacts } from "../../../model/skin/closeUp";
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

export function useF6(
  on: boolean,
  box: RefObject<HTMLElement | null>,
  bars: RefObject<HTMLElement | null>,
  showBars: (() => void) | null,
  focusStage: () => void,
): void {
  const store = useAppStore();
  const show = useRef(showBars);
  useEffect(() => {
    show.current = showBars;
  });
  const told = useRef(false);
  useEffect(() => {
    if (!on) return;
    const key = (e: KeyboardEvent) => {
      const phone = box.current;
      if (phone === null || overlayOpen()) return;
      const at = document.activeElement;
      const typing = at === phone || at === document.body;
      // Tab pressed by who came here by the keyboard: they may be looking for the way out
      if (e.code === "Tab" && typing && !told.current && phone.matches(":focus-visible")) {
        told.current = true;
        store.getState().showNotice({ text: "Tab is the phone's: F6 leaves the phone", error: false });
      }
      if (e.code !== "F6" || e.ctrlKey || e.altKey || e.metaKey) return;
      e.preventDefault();
      const inKeys = !typing && at?.closest("[data-phone-keys]") != null;
      const first = document.querySelector<HTMLElement>("[data-phone-keys] [data-key][tabindex='0']");
      if (typing && first !== null) first.focus();
      else if (typing || inKeys) {
        show.current?.();
        bars.current?.querySelector<HTMLElement>("a[href], button:not(:disabled)")?.focus();
      } else focusStage();
    };
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("keydown", key, true);
    };
  }, [on, box, bars, focusStage, store]);
}
