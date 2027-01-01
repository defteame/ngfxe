// SPDX-License-Identifier: MPL-2.0
// Home's note of the phones whose files the browser deleted (`../../store/gonePhones.ts`): which, why, and the way back
// for one that was exported. It stands until it is closed, over a reload too. First among Home's notes.

import { FolderOpenIcon } from "lucide-react";

import { goneWords } from "../../model/library/goneWords";
import { useApp, useAppStore, usePicks } from "../../store/context";
import { HomeNote } from "./HomeNote";
import { HomeNoteButton } from "./HomeNoteButton";

export function GoneNote() {
  const act = useAppStore().getState;
  const names = useApp((s) => s.gonePhones);
  const picks = usePicks();
  if (names.length === 0) return null;
  return (
    <HomeNote
      data-gone-phones=""
      action={
        picks ? (
          <HomeNoteButton
            variant="outline"
            onClick={() => {
              act().pick("instance");
            }}
          >
            <FolderOpenIcon /> Import phone instance…
          </HomeNoteButton>
        ) : null
      }
      close="Close the note about the deleted phones"
      onClose={() => {
        act().closeGone();
      }}
    >
      {goneWords(names)}
    </HomeNote>
  );
}
