// SPDX-License-Identifier: MPL-2.0
// The sound held back by the browser until a tap or a click (`../../../model/status/heldWords.ts`), said in the page's
// one place for such words (`./NoteStrip.tsx`): once a hold, gone at the next tap, when the sound comes through, or
// after four seconds. The bar's sound sign shows it for as long as it is held.

import { useEffect, useState } from "react";

import { HELD_SAID_MS, heldHint } from "../../../model/status/heldWords";
import { soundOut } from "../../../model/status/status";
import { useTouch } from "../../../shared/layout/touch";
import { useApp } from "../../../store/context";
import { StageNote } from "./StageNote";

/** `quiet`: the phone alone on the screen, where nothing but an error is said; `waits`: the page says something else of
 *  the phone first (`./BackNote.tsx`). */
export function SoundNote({ quiet, waits = false }: { quiet: boolean; waits?: boolean }) {
  const touch = useTouch();
  const held = useApp(
    (s) => s.phone !== null && soundOut(s.phone.status, s.phone.options.sound, s.soundHeld) === "held",
  );
  const stands = held && !quiet && !waits;
  const [over, setOver] = useState(false);
  useEffect(() => {
    if (!stands) return;
    const end = () => {
      setOver(true);
    };
    const timer = setTimeout(end, HELD_SAID_MS);
    window.addEventListener("pointerup", end, true);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("pointerup", end, true);
      setOver(false);
    };
  }, [stands]);
  if (!stands || over) return null;
  return (
    <StageNote rank="sound" room="none" data-hint="sound">
      {heldHint(touch)}
    </StageNote>
  );
}
