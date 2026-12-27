// SPDX-License-Identifier: MPL-2.0
// *Delete…*: the files to be deleted from the running phone, asked about first, as the phone itself asks nobody: by their
// names where they are few, else by how many there are of each kind. An app goes with what it saved. What can't be deleted of them (the phone's own files,
// one it is still writing) is said and left. Files on the card of a running phone that takes files there alone are deleted while
// it is switched off, which the same question says. A *Delete* ends their choice: what comes in their place was not chosen. The
// keyboard then goes to the row after them (`after`), as theirs go.

import { useRef, useState } from "react";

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

import type { Listed } from "../../model/files/apps";
import { fileMark, rowAfter } from "../../model/files/listing";
import {
  CARD_DELETE_GO,
  CARD_DELETE_WHY,
  DELETED_ON_PHONE,
  DELETED_RUNNING,
  deletedKept,
  deletedKinds,
  deleteWords,
  savedGoes,
  undeletable,
} from "../../model/files/words";
import { useAppStore } from "../../store/context";
import type { Files } from "./useFiles";

export function DeleteAsk({
  f,
  files,
  onClose,
  after,
}: {
  f: Files;
  files: readonly Listed[] | null;
  onClose: () => void;
  /** Gives the keyboard to a file's row (by its id); false where it has none. */
  after?: (id: string) => boolean;
}) {
  const store = useAppStore();
  // what was asked about, while the dialog closes
  const [last, setLast] = useState<readonly Listed[]>([]);
  if (files !== null && files !== last) setLast(files);
  const held = last.filter(f.deletable);
  const off = f.byCard && f.running;
  const left = last.filter((x) => !f.deletable(x));
  const said = [
    deletedKinds(held),
    off ? CARD_DELETE_WHY : null,
    savedGoes(held),
    deletedKept(held),
    f.byCard && left.length > 0 ? (f.reachable ? DELETED_RUNNING : DELETED_ON_PHONE) : undeletable(left),
  ];
  // the row after the deleted ones, or before them where they were the last
  const next = useRef<string | null>(null);
  return (
    <AlertDialog
      open={files !== null}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <AlertDialogContent
        data-delete-ask={held.length}
        onCloseAutoFocus={(e) => {
          const id = next.current;
          next.current = null;
          if (id !== null && after?.(id) === true) e.preventDefault();
        }}
      >
        <AlertDialogHeader>
          <AlertDialogTitle className="wrap-anywhere">{deleteWords(held)}</AlertDialogTitle>
          <AlertDialogDescription>{said.filter((x) => x !== null).join(" ")}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() => {
              const asked = new Set(last.map(fileMark));
              next.current = rowAfter(f.listing.files, asked);
              f.choose(new Set([...f.chosen].filter((m) => !asked.has(m))));
              void store.getState().deleteFiles(held, f.phone);
            }}
          >
            {off ? CARD_DELETE_GO : "Delete"}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
