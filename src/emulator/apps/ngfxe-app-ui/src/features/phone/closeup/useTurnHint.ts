// SPDX-License-Identifier: MPL-2.0
// Whether the page says how a phone is held that lies on its side in it (`./TurnHint.tsx`): once in a browser, until it
// is answered, the page has turned with it, or it was there long enough. A press of the phone doesn't end it: the room
// it leaves would move the display under the finger.

import { useEffect, useRef, useState } from "react";

import { useFrame } from "@ngfxe/ui-kit/frame";
import { useApp, useAppStore } from "../../../store/context";

/** How long the phone lies so before it is said, ms: a sensor that tells of itself has turned the page by then. */
const AFTER_MS = 500;

/** How long it is said, ms: its words and two buttons read twice. */
const SAID_MS = 10_000;

/** `no`: not to be said; `waits`: about to be, its room at the stage's foot taken from the first picture, so the phone
 *  never gives way to it later; `said`. */
export type TurnHint = "no" | "waits" | "said";

export function useTurnHint(): TurnHint {
  const store = useAppStore();
  const seen = useApp((s) => s.turnSeen);
  const { laid } = useFrame();
  const lies = !seen && laid !== 0;
  const [stood, setStood] = useState(false);
  useEffect(() => {
    if (!lies) return;
    const timer = setTimeout(() => {
      setStood(true);
    }, AFTER_MS);
    return () => {
      clearTimeout(timer);
      setStood(false);
    };
  }, [lies]);
  const said = lies && stood;
  const was = useRef(false);
  useEffect(() => {
    if (was.current && !said) store.getState().noteTurnSeen();
    was.current = said;
    if (!said) return;
    const over = setTimeout(() => {
      store.getState().noteTurnSeen();
    }, SAID_MS);
    return () => {
      clearTimeout(over);
    };
  }, [store, said]);
  return said ? "said" : lies ? "waits" : "no";
}
