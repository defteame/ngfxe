// SPDX-License-Identifier: MPL-2.0
// The whole phone held sideways, its display pressed though it takes no touch: said once a run, over it, as the close
// up says it (`./useUntouched.ts`).

import { useEffect, type RefObject } from "react";

import { boxOf, pointOf } from "@ngfxe/ui-kit/frame";
import { usePhoneUi } from "../PhoneUi";
import { StageNote } from "../stage/StageNote";
import { seenScreen } from "../stage/stageGeometry";
import { UntouchedNote } from "./UntouchedNote";
import { useUntouched } from "./useUntouched";

export function UntouchedWhole({ box, worded }: { box: RefObject<HTMLElement | null>; worded: boolean }) {
  const ui = usePhoneUi();
  const { words, tapped } = useUntouched(ui.held.size > 0);
  useEffect(() => {
    const el = box.current;
    if (el === null) return;
    const down = (e: PointerEvent) => {
      if (e.target instanceof Element && e.target.closest("[data-key]") !== null) return;
      const lcd = boxOf(seenScreen(el));
      const { x, y } = pointOf(e);
      if (lcd !== undefined && x > lcd.left && x < lcd.right && y > lcd.top && y < lcd.bottom) tapped();
    };
    el.addEventListener("pointerdown", down);
    return () => {
      el.removeEventListener("pointerdown", down);
    };
  }, [box, tapped]);
  return words ? (
    <StageNote box={box}>
      <UntouchedNote worded={worded} />
    </StageNote>
  ) : null;
}
