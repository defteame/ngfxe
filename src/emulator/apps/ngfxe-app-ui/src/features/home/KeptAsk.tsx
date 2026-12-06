// SPDX-License-Identifier: MPL-2.0
// A phone kept under another machine behaviour than this ngfxe's
// (`docs/architecture/machine.md#versions-and-the-behaviour-number`): said at Start, with the choice to keep it as it
// is or start it afresh from its flash image.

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

export function KeptAsk() {
  const store = useAppStore();
  const ask = useApp((s) => (s.dialog === "kept" ? s.keptAsk : null));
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
            It may not run as before. Keep it, or reset it (its memory is erased)?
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
