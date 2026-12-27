// SPDX-License-Identifier: MPL-2.0
// *Delete…* of a folder on a phone's memory card, or of a person's own in a running phone's memory that a link reaches, with
// all there is in it: asked about first. Over a link the phone stays on. Else the card is changed as it lies under the
// phone's battery, so a running phone is switched off for it and starts again, which the question says.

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

import type { PhoneFolder } from "../../core/types";
import type { FolderRow } from "../../model/files/listing";
import { CARD_DELETE_GO, CARD_DELETE_WHY, folderFrom, folderHolds } from "../../model/files/words";
import { useAppStore } from "../../store/context";
import type { Files } from "./useFiles";

/** *Delete…* of a folder of the card (null: not asked). */
export function DeleteFolder({ f, folder, onClose }: { f: Files; folder: FolderRow | null; onClose: () => void }) {
  const store = useAppStore();
  // what was asked about, while the dialog closes
  const [last, setLast] = useState<{ row: FolderRow; held: PhoneFolder | null } | null>(null);
  if (folder !== null && folder !== last?.row) setLast({ row: folder, held: f.folderHeld(folder) });
  if (last === null) return null;
  const { row, held } = last;
  const off = f.running && !(held !== null && f.over(held));
  const card = held === null || held.held.card === true;
  const said = [folderHolds(row, card), off ? CARD_DELETE_WHY : null];
  return (
    <AlertDialog
      open={folder !== null}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <AlertDialogContent data-delete-folder-ask="">
        <AlertDialogHeader>
          <AlertDialogTitle className="wrap-anywhere">{`Delete the folder ${row.name} from ${folderFrom(card)}?`}</AlertDialogTitle>
          <AlertDialogDescription>{said.filter((x) => x !== null).join(" ")}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() => {
              const now = f.folderHeld(row);
              if (now !== null) void store.getState().deleteFolder(now, f.phone);
            }}
          >
            {off ? CARD_DELETE_GO : "Delete"}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
