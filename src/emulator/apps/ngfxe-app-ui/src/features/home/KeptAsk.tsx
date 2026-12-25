// SPDX-License-Identifier: MPL-2.0
// A phone kept under another machine behaviour than this ngfxe's
// (`docs/architecture/machine.md#versions-and-the-behaviour-number`): said at Start, with the choice to keep it as it
// is or start it afresh from its flash image, and what that loses.

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@ngfxe/ui-kit/components/alert-dialog";
import { useApp, useAppStore } from "../../store/context";
import { cardOf } from "../../store/phones";

export function KeptAsk() {
  const store = useAppStore();
  const ask = useApp((s) => (s.dialog === "kept" ? s.keptAsk : null));
  // a memory card in its slot stays at the reset, as *Reset to factory state…* says too
  const card = useApp((s) => cardOf(s, ask?.key ?? null)?.card_slot?.card !== undefined);
  const act = store.getState;
  return (
    <AlertDialog
      open={ask !== null}
      onOpenChange={(o) => {
        if (!o) store.getState().closeDialog();
      }}
    >
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>Another ngfxe version</AlertDialogTitle>
          <AlertDialogDescription>
            It may not run as before. Keep it, or reset it? A reset erases the phone&apos;s memory and puts in a new SIM
            card: contacts, messages and settings are lost.{card ? " The memory card stays." : ""}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() => {
              void act().answerKept(false);
            }}
          >
            Reset it and start
          </AlertDialogAction>
          <AlertDialogAction
            onClick={() => {
              void act().answerKept(true);
            }}
          >
            Keep it and start
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
