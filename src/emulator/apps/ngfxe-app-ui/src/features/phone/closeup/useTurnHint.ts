// SPDX-License-Identifier: MPL-2.0
// Whether a page says that it lies turned because the phone does (`./TurnHint.tsx`): once in a browser, gone by itself or
// at the next tap.

import { useEffect, useRef } from "react";

import { useFrame } from "@ngfxe/ui-kit/frame";
import { useApp, useAppStore } from "../../../store/context";

/** The words about the turned page go by themselves after this long, ms: a phone whose screen is kept upright says
 *  nothing of being turned. */
const TURN_MS = 12000;

/** The phone lies on its side, read from the left or the right: what its sensor says where a page is told unasked. */
function onSide(e: DeviceOrientationEvent): boolean {
  if (e.gamma === null || e.beta === null) return false;
  const nod = Math.abs(e.beta);
  return Math.abs(e.gamma) > 35 && (nod < 25 || nod > 155);
}

/** Whether the words that the page lies turned are said: until a tap anywhere, a key, or the phone is turned (the
 *  system turns the page, or its sensor says so). */
export function useTurnHint(pressed: boolean): boolean {
  const store = useAppStore();
  const seen = useApp((s) => s.turnSeen);
  const { turn } = useFrame();
  const said = !seen && turn !== 0;
  const was = useRef(false);
  useEffect(() => {
    if (was.current && !said) store.getState().noteTurnSeen();
    was.current = said;
    if (!said) return;
    const noted = () => {
      store.getState().noteTurnSeen();
    };
    const turned = (e: DeviceOrientationEvent) => {
      if (onSide(e)) noted();
    };
    const timer = setTimeout(noted, TURN_MS);
    window.addEventListener("click", noted);
    window.addEventListener("deviceorientation", turned);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("click", noted);
      window.removeEventListener("deviceorientation", turned);
    };
  }, [store, said]);
  useEffect(() => {
    if (said && pressed) store.getState().noteTurnSeen();
  }, [store, said, pressed]);
  return said;
}
