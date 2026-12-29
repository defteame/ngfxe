// SPDX-License-Identifier: MPL-2.0
// A finger's tap on a display that takes no touch: what does work lights up at every one, and at the first on a phone it
// is said too (`./UntouchedNote.tsx`), whichever way the phone is shown, gone by itself or at the next press anywhere.

import { useCallback, useEffect, useRef, useState } from "react";

import type { Face } from "../../../core/types";

/** How long the words about a display without touch stay, and what does work is lit, ms. */
const SAID_MS = 4500;
const LIT_MS = 1100;

/** The phones that were told, as long as the page has them. */
const told = new WeakSet<Face>();

/** A tap on a display of `face` that takes none: what does work lit, and said the first time. `pressed`: a key is. */
export function useUntouched(face: Face, pressed: boolean) {
  const [lit, setLit] = useState(false);
  const [words, setWords] = useState(false);
  const timers = useRef<ReturnType<typeof setTimeout>[]>([]);
  const clear = () => {
    for (const t of timers.current) clearTimeout(t);
    timers.current = [];
  };
  useEffect(() => clear, []);
  if (pressed && words) setWords(false);
  useEffect(() => {
    if (!words) return;
    // the press that brought them is over with this listener's turn: the next one, wherever it is
    const next = () => {
      setWords(false);
    };
    window.addEventListener("pointerdown", next, true);
    window.addEventListener("keydown", next, true);
    return () => {
      window.removeEventListener("pointerdown", next, true);
      window.removeEventListener("keydown", next, true);
    };
  }, [words]);
  const tapped = useCallback(() => {
    clear();
    setLit(true);
    timers.current.push(
      setTimeout(() => {
        setLit(false);
      }, LIT_MS),
      setTimeout(() => {
        setWords(false);
      }, SAID_MS),
    );
    if (told.has(face)) return;
    told.add(face);
    setWords(true);
  }, [face]);
  return { lit, words, tapped };
}
