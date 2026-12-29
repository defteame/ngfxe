// SPDX-License-Identifier: MPL-2.0
// Whether a phone's Caps key is on. The phone has no light for it and says it nowhere the page reads: its presses on
// the page are counted from the phone's start, where it is off.

import { useCallback, useEffect, useRef, useState } from "react";

import type { PhoneSession } from "../../../store/store";

/** The Caps key while it is on (null: off, or none), and what a pressed key is told to. */
export function useCaps(phone: PhoneSession): { caps: number | null; pressed: (key: number) => void } {
  const key = phone.face.names.indexOf("kb-caps");
  const [on, setOn] = useState(false);
  const last = useRef({ of: phone.key, at: 0 });
  const { guest_ms: at } = phone.status;
  useEffect(() => {
    // another phone, or this one started again or gone back to a snapshot
    if (last.current.of !== phone.key || at < last.current.at) setOn(false);
    last.current = { of: phone.key, at };
  }, [phone.key, at]);
  const pressed = useCallback(
    (k: number) => {
      if (k === key) setOn((was) => !was);
    },
    [key],
  );
  return { caps: on && key >= 0 ? key : null, pressed };
}
