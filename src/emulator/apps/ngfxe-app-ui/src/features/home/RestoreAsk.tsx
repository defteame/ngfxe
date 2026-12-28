// SPDX-License-Identifier: MPL-2.0
// Whether the running phone is to start again from a snapshot, and what that loses: asked of one chosen in the Snapshots
// list (`./SnapshotList.tsx`) and of one from an earlier run, which can't load into this one
// (`../phone/panels/EarlierRunAsk.tsx`). The keyboard is on Cancel, and the phone runs on until Restore is chosen.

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
import type { SnapshotInfo } from "../../core/types";
import { moment, snapshotName } from "../../model/library/words";
import { useApp, useAppStore } from "../../store/context";
import { cardOf } from "../../store/phones";

/** The question about `snapshot` of the phone `phone` (its key). `earlier`: it is known to be from an earlier run, which
 *  the question then says; `onClose`: answered or given up; `closeFocus`: where the keyboard goes then. */
export function RestoreAsk({
  open = true,
  phone,
  snapshot,
  earlier = false,
  onClose,
  closeFocus,
}: {
  open?: boolean;
  phone: string;
  snapshot: Pick<SnapshotInfo, "file" | "name" | "taken" | "rewind">;
  earlier?: boolean;
  onClose: () => void;
  closeFocus: (e: Event) => void;
}) {
  const store = useAppStore();
  const name = useApp((s) => cardOf(s, phone)?.name ?? "this phone");
  // its time, where its name does not say it
  const timed = snapshot.taken > 0 && (snapshot.name !== "" || snapshot.rewind);
  return (
    <AlertDialog
      open={open}
      onOpenChange={(now) => {
        if (!now) onClose();
      }}
    >
      <AlertDialogContent onCloseAutoFocus={closeFocus} data-restore-ask="">
        <AlertDialogHeader>
          <AlertDialogTitle>Restore this snapshot?</AlertDialogTitle>
          <AlertDialogDescription asChild>
            <div className="flex flex-col gap-2">
              <p>
                <strong className="font-strong break-words text-foreground">{snapshotName(snapshot)}</strong>
                {timed ? <span className="block">{moment(snapshot.taken)}</span> : null}
              </p>
              <p>
                {earlier ? `It's from an earlier run of ${name}. ` : ""}
                The phone starts again as it was then, and what it has saved since is lost: contacts, messages, settings
                and files. A call or transfer under way is cut off.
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
              store.getState().restoreSnapshot(snapshot.file);
            }}
          >
            Restore
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
