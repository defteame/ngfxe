// SPDX-License-Identifier: MPL-2.0
// That a phone is off which was on: it is dark, its machine runs on, and only its power key does anything. Or, on a
// closed communicator, that its telephone alone is. What is off, and the key beside it, in the page's one place for such
// words (`./NoteStrip.tsx`), the same on every phone and whatever switched it off. A phone that its battery keeps dark
// says so itself (`./EmptyBattery.tsx`), as does one that is off for its memory card (`./CardOff.tsx`).

import { useState } from "react";

import { telephoneDark } from "../../../model/skin/power";
import { batteryNote, chargedEnough, wakes } from "../../../model/status/emptyBattery";
import { useApp, useAppStore } from "../../../store/context";
import type { AppState } from "../../../store/store";
import { StageNote } from "./StageNote";

/** What is off of the phone shown, where its power key would switch it on; null where nothing, and while it is on its
 *  way up, asked by its key or by the button at `pressed` of the machine's time: a second press would switch it off
 *  again. */
function offOf({ phone: p, pulse, switchingOff }: AppState, pressed: number | null): "phone" | "telephone" | null {
  if (p?.state !== "running" || switchingOff) return null;
  // charged from empty: it was never on, and nothing switched it off
  if (chargedEnough(p.status, p.startAsk)) return wakes(p.startAsk, pressed, pulse.guest_ms) ? null : "phone";
  if (p.status.switched_off !== true && (p.wasOn !== true || p.status.powered))
    return telephoneDark(p) ? "telephone" : null;
  const at = pulse.guest_ms;
  return batteryNote(p.status, at, p.startAsk) !== null || wakes(p.startAsk, pressed, at) ? null : "phone";
}

/** None while the menu's sheet lies over the page (`covered`). `onPressed`: its button goes, so the phone has the
 *  keys. */
export function OffNote({ covered, onPressed }: { covered: boolean; onPressed: () => void }) {
  const store = useAppStore();
  const [pressed, setPressed] = useState<number | null>(null);
  const off = useApp((s) => offOf(s, pressed));
  // once it is on, that press is over: switched off again right after, it says so at once. One that charges may count as
  // powered before
  const on = useApp((s) => s.phone?.status.powered === true && s.phone.startAsk?.charges !== true);
  if (on && pressed !== null) setPressed(null);
  if (off === null || covered) return null;
  return (
    <StageNote
      acts={[
        {
          words: "Switch it on",
          act: () => {
            setPressed(store.getState().pulse.guest_ms);
            store.getState().runCommand("power");
            onPressed();
          },
        },
      ]}
      data-off-note={off}
    >
      The {off} is off
    </StageNote>
  );
}
