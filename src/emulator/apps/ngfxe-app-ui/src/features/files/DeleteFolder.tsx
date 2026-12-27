// SPDX-License-Identifier: MPL-2.0
// *Delete…* of a folder on a phone's memory card, or of a person's own in the memory of a phone whose drives are reached,
// with all there is in it: asked about first. Over a link the phone stays on. Else the card is changed as it lies under the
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

import type { FolderRow } from "../../model/files/listing";
import { CARD_DELETE_GO, CARD_DELETE_WHY, folderFrom, folderHolds } from "../../model/files/words";
import { useAppStore } from "../../store/context";
import type { Files } from "./useFiles";

/** *Delete…* of a folder of the card (null: not asked). */
export function DeleteFolder({ f, folder, onClose }: { f: Files; folder: FolderRow | null; onClose: () => void }) {
  const store = useAppStore();
  // what was asked about, while the dialog closes
  const [last, setLast] = useState<FolderRow | null>(null);
  if (folder !== null && folder !== last) setLast(folder);
  if (last === null) return null;
  const off = f.running && !f.reached;
  const card = f.folderHeld(last)?.held.card === true || !f.reached;
  const said = [folderHolds(last, card), off ? CARD_DELETE_WHY : null];
  return (
    <AlertDialog
      open={folder !== null}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <AlertDialogContent data-delete-folder-ask="">
        <AlertDialogHeader>
          <AlertDialogTitle className="wrap-anywhere">{`Delete the folder ${last.name} from ${folderFrom(card)}?`}</AlertDialogTitle>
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
            {off ? CARD_DELETE_GO : "Delete"}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
