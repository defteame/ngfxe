// SPDX-License-Identifier: MPL-2.0
// While a communicator's telephone is being switched on or off, which takes the phone a few seconds and up to half a
// minute: what is going on (`./NoteStrip.tsx`). A larger window's status bar says it
// (`../shell/DesktopStatusBar.tsx`), so nothing stands under the phone there but in full screen, which has no bar. The
// lid stays the person's: moved, it gives the switching up (`ngfxe-app-driver`), and the words go.

import { Spinner } from "@ngfxe/ui-kit/components/form";

import { telephoneBeing } from "../../../model/skin/power";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp } from "../../../store/context";
import { useImmersive } from "../immersive";
import { StageNote } from "./StageNote";

export function TelephoneNote({ covered }: { covered: boolean }) {
  const { shell } = useShellLayout();
  const immersive = useImmersive();
  const words = useApp((s) => (s.phone === null ? null : telephoneBeing(s.phone)));
  if (words === null || covered || (shell !== "phone" && !immersive)) return null;
  return (
    <StageNote icon={<Spinner />} data-telephone-note="">
      {words}
    </StageNote>
  );
}
