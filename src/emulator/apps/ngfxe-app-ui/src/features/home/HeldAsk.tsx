// SPDX-License-Identifier: MPL-2.0
// A phone another tab of this browser runs (`core/owner.ts`): said at Start, with the choice to take it over here — it
// stops in the other tab — or to leave it. A tab that ended lets it go a moment after: the Start then goes on by itself.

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

/** A phone another tab runs: said at Start, with Take it over here and Cancel. */
export function HeldAsk() {
  const store = useAppStore();
  const ask = useApp((s) => (s.dialog === "held" ? s.heldAsk : null));
  const act = store.getState;
  return (
    <AlertDialog
      open={ask !== null}
      onOpenChange={(o) => {
        if (!o) void act().answerHeld(false);
      }}
    >
      <AlertDialogContent data-held-ask="">
        <AlertDialogHeader>
          <AlertDialogTitle>This phone is open in another tab</AlertDialogTitle>
          <AlertDialogDescription>
            Taking it over stops it in the other tab. If that tab is closing, the phone starts here on its own.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            onClick={() => {
              void act().answerHeld(true);
            }}
          >
            Take it over here
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
