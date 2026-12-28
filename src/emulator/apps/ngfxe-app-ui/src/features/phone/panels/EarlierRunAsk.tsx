// SPDX-License-Identifier: MPL-2.0
// A snapshot of the running phone from an earlier run, which can't load into this one: whether the phone is to start
// again from it, and what that loses. A shortcut brings the question and never the answer: the keyboard is on Cancel, and
// the phone runs on until Restore is chosen. One the phone would not go on from as it is set now never comes here
// (`./OldSnapshotDialog.tsx`).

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
import { moment, snapshotName } from "../../../model/library/words";
import { useApp, useAppStore } from "../../../store/context";
import { cardOf } from "../../../store/phones";

export function EarlierRunAsk({ focusBack }: { focusBack: () => void }) {
  const store = useAppStore();
  const run = useApp((s) => (s.phone === null ? null : s.earlierRun));
  const phone = useApp((s) => cardOf(s, s.earlierRun?.key ?? null)?.name ?? "this phone");
  if (run === null) return null;
  const act = store.getState;
  // its time, where its name does not say it
  const timed = run.taken > 0 && (run.name !== "" || run.rewind);
  return (
    <AlertDialog
      open
      onOpenChange={(open) => {
        if (!open) act().closeEarlierRun();
      }}
    >
      <AlertDialogContent
        onCloseAutoFocus={(e) => {
          e.preventDefault();
          focusBack();
        }}
      >
        <AlertDialogHeader>
          <AlertDialogTitle>Restore this snapshot?</AlertDialogTitle>
          <AlertDialogDescription asChild>
            <div className="flex flex-col gap-2">
              <p>
                <strong className="font-strong break-words text-foreground">{snapshotName(run)}</strong>
                {timed ? <span className="block">{moment(run.taken)}</span> : null}
              </p>
              <p>
                It&apos;s from an earlier run of {phone}. The phone starts again as it was then, and what it has saved
                since is lost: contacts, messages, settings and files. A call or transfer under way is cut off.
              </p>
              <p>To be able to come back to the phone as it is now, save a snapshot of it first.</p>
            </div>
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() => {
              act().restoreSnapshot(run.file);
            }}
          >
            Restore
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
