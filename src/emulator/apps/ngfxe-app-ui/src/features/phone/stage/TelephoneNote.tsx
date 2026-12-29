// SPDX-License-Identifier: MPL-2.0
// While a communicator's telephone is being switched on or off, which takes the phone a few seconds and up to half a
// minute: what is going on, in the strip over the phone's bar (`./NoteStrip.tsx`). A larger window's status bar says it
// (`../shell/DesktopStatusBar.tsx`), so nothing stands over the phone there but in full screen, which has no bar. The
// lid stays the person's: moved, it gives the switching up (`ngfxe-app-driver`), and the words go.

import { useContext, type RefObject } from "react";

import { Spinner } from "@ngfxe/ui-kit/components/form";

import { telephoneBeing } from "../../../model/skin/power";
import { useApp } from "../../../store/context";
import { useImmersive } from "../immersive";
import { NoteStripContext } from "./NoteStrip";
import { StageNote } from "./StageNote";

export function TelephoneNote({ box, covered }: { box: RefObject<HTMLElement | null>; covered: boolean }) {
  const strip = useContext(NoteStripContext);
  const immersive = useImmersive();
  const words = useApp((s) => (s.phone === null ? null : telephoneBeing(s.phone)));
  if (words === null || covered || (strip === null && !immersive)) return null;
  return (
    <StageNote box={box} variant="primary" icon={<Spinner />} data-telephone-note="">
      {words}
    </StageNote>
  );
}
