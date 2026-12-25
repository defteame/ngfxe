// SPDX-License-Identifier: MPL-2.0
// *Delete…* of a folder on a phone's memory card with all there is in it: asked about first. The card is under the phone's
// battery, so a running phone is switched off for it and starts again, which the question says.

import { useState } from "react";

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

import type { FolderRow } from "../../model/files/listing";
import { CARD_DELETE_GO, CARD_DELETE_WHY, folderHolds } from "../../model/files/words";
import { useAppStore } from "../../store/context";
import type { Files } from "./useFiles";

/** *Delete…* of a folder of the card (null: not asked). */
export function DeleteFolder({ f, folder, onClose }: { f: Files; folder: FolderRow | null; onClose: () => void }) {
  const store = useAppStore();
  // what was asked about, while the dialog closes
  const [last, setLast] = useState<FolderRow | null>(null);
  if (folder !== null && folder !== last) setLast(folder);
  if (last === null) return null;
  const said = [folderHolds(last), f.running ? CARD_DELETE_WHY : null];
  return (
    <AlertDialog
      open={folder !== null}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <AlertDialogContent data-delete-folder-ask="">
        <AlertDialogHeader>
          <AlertDialogTitle className="wrap-anywhere">{`Delete the folder ${last.name} from the memory card?`}</AlertDialogTitle>
          <AlertDialogDescription>{said.filter((x) => x !== null).join(" ")}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() => {
              const held = f.folderHeld(last);
              if (held !== null) void store.getState().deleteFolder(held, f.phone);
            }}
          >
            {f.running ? CARD_DELETE_GO : "Delete"}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
