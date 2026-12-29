// SPDX-License-Identifier: MPL-2.0
// A key of the phone that has the keyboard's focus, pressed by Enter or Space as any button is: once, whatever the
// computer repeats, and past the keys kept for the next one, so Shift stays for the letter after it.

import type { KeyboardEvent } from "react";

import type { Hands } from "../../../model/input/latch";
import { TAP_MS } from "../PhoneUi";

export const tapByKey =
  (hands: Hands, key: number) =>
  (e: KeyboardEvent): void => {
    if (e.key !== "Enter" && e.key !== " ") return;
    e.preventDefault();
    if (e.repeat) return;
    hands.pressKey(key, true);
    setTimeout(() => {
      hands.pressKey(key, false);
    }, TAP_MS);
  };
