// SPDX-License-Identifier: MPL-2.0
// Captured sounds (LLE mode's): each sound the phone made, whole and in machine time, to play and save — all those
// kept, newest first, the dialog's body scrolling.

import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { useApp } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import { useClose } from "./useClose";
import { SoundsList } from "./SoundsList";

/** Captured sounds (LLE mode's): each sound the phone made, whole and in machine time — the phone's own DSP code runs
 *  below real time while it is busy, so what the speakers play comes in fragments — each to save. */
export function SoundsDialog() {
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "sounds");
  const close = useClose();
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusStage}
      title="Captured sounds"
      description="Every sound the phone plays, whole, as a WAV file."
    >
      <SoundsList />
    </Dialog>
  );
}
