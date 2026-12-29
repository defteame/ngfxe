// SPDX-License-Identifier: MPL-2.0
// Whether a phone's Caps key is on. The phone has no light for it and says it nowhere the page reads: its presses on
// the page are counted from the phone's start, or from the snapshot it went back to; at either it is taken for off, and
// it takes no press before the phone has drawn.

import { useCallback, useState } from "react";

import { BOARD } from "../../../model/skin/keys";
import type { PhoneSession } from "../../../store/store";

/** The Caps key while it is on (null: off, or none), and what a pressed key is told to. */
export function useCaps(phone: PhoneSession): { caps: number | null; pressed: (key: number) => void } {
  const key = phone.face.names.indexOf(BOARD.caps);
  const [on, setOn] = useState(false);
  // another start of the phone, or this one gone back to a snapshot: counted anew
  const since = `${String(phone.session)}/${String(phone.restores)}`;
  const [counted, setCounted] = useState(since);
  if (counted !== since) {
    setCounted(since);
    setOn(false);
  }
  const hears = phone.status.drawn;
  const pressed = useCallback(
    (k: number) => {
      if (k === key && hears) setOn((was) => !was);
    },
    [key, hears],
  );
  return { caps: on && key >= 0 ? key : null, pressed };
}
