// SPDX-License-Identifier: MPL-2.0
// The whole phone held sideways, its display pressed though it takes no touch: said once on it, as the close up says it
// (`./useUntouched.ts`).

import { useEffect, type RefObject } from "react";

import { laidBoxOf, laidPointOf } from "@ngfxe/ui-kit/frame";

import type { Face } from "../../../core/types";
import type { CloseUpFacts } from "../../../model/skin/closeUp";
import type { Box } from "../../../model/skin/scene";
import { usePhoneUi } from "../PhoneUi";
import { seenScreen } from "../stage/stageGeometry";
import { UntouchedNote } from "./UntouchedNote";
import { useUntouched } from "./useUntouched";

/** `at`: the display's box in the phone's (`box`). */
export function UntouchedWhole({
  face,
  display,
  box,
  at,
}: {
  face: Face;
  display: CloseUpFacts["display"];
  box: RefObject<HTMLElement | null>;
  at: Box | undefined;
}) {
  const ui = usePhoneUi();
  const { words, tapped } = useUntouched(face, ui.held.size > 0);
  useEffect(() => {
    const el = box.current;
    if (el === null) return;
    const down = (e: PointerEvent) => {
      if (e.target instanceof Element && e.target.closest("[data-key]") !== null) return;
      const lcd = laidBoxOf(seenScreen(el));
      const { x, y } = laidPointOf(e);
      if (lcd !== undefined && x > lcd.left && x < lcd.right && y > lcd.top && y < lcd.bottom) tapped();
    };
    el.addEventListener("pointerdown", down);
    return () => {
      el.removeEventListener("pointerdown", down);
    };
  }, [box, tapped]);
  return words && at !== undefined ? (
    <UntouchedNote at={at} display={display} by={display.commands > 0 ? "buttons" : null} />
  ) : null;
}
