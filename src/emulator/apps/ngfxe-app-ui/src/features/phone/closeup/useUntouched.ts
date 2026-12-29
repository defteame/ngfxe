// SPDX-License-Identifier: MPL-2.0
// A finger's tap on a display that takes no touch: what does work lights up at every one, and at a run's first tap it is
// said too (`./UntouchedNote.tsx`), gone by itself or at the next key.

import { useCallback, useEffect, useRef, useState } from "react";

/** How long the words about a display without touch stay, and what does work is lit, ms. */
const SAID_MS = 4500;
const LIT_MS = 1100;

/** A tap on a display that takes none: what does work lit, and said the first time. */
export function useUntouched(pressed: boolean) {
  const [lit, setLit] = useState(false);
  const [words, setWords] = useState(false);
  const said = useRef(false);
  const timers = useRef<ReturnType<typeof setTimeout>[]>([]);
  const clear = () => {
    for (const t of timers.current) clearTimeout(t);
    timers.current = [];
  };
  useEffect(() => clear, []);
  if (pressed && words) setWords(false);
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
    if (said.current) return;
    said.current = true;
    setWords(true);
  }, []);
  return { lit, words, tapped };
}
