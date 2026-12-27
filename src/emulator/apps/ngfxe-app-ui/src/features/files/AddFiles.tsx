// SPDX-License-Identifier: MPL-2.0
// *Add files…* of a running phone: files picked go to it through its install queue, over its cable, each where the phone
// keeps its kind, or into the folder of its Gallery that is shown, where any file goes and the phone decides what it
// opens. What is dropped on the page goes the same way. In a folder of the memory card, of any phone, they go onto the card as
// a card reader puts them, a running phone switched off and on again for it (the person asked first); so too from anywhere on
// a phone whose links take none, each file where the phones keep its kind.

import { FilePlusIcon } from "lucide-react";
import { useRef } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";

import { CONTENT_ACCEPT } from "../../core/files";
import { ADD_FILES } from "../../model/files/words";
import { cardIn } from "../../store/can";
import { useAppStore } from "../../store/context";
import type { Files } from "./useFiles";

export function AddFiles({ f }: { f: Files }) {
  const store = useAppStore();
  const input = useRef<HTMLInputElement>(null);
  const folder = f.into;
  // on the memory card: into the folder of it that is shown, or each where the phones keep its kind. A phone whose drives are
  // reached takes them over its link, into a folder of its card too
  const card = f.byCard || (folder?.held.card === true && !f.reached);
  return (
    <>
      <Button
        variant="secondary"
        size="sm"
        // nothing more while a card is being changed: its phone is off for it
        disabled={f.cardBusy}
        data-add-files=""
        onClick={() => {
          const s = store.getState();
          // no card in: said before any file is asked for. Then the host's own dialog where it has one
          if (card && folder === null && !cardIn(s, f.phone)) void s.addToCard(f.phone, null);
          else if (!f.asks) input.current?.click();
          else if (card) void s.addToCard(f.phone, folder);
          else s.addFiles(folder);
        }}
      >
        <FilePlusIcon /> {ADD_FILES}
      </Button>
      {f.asks ? null : (
        <input
          ref={input}
          id="ngfxe_add"
          type="file"
          multiple
          hidden
          tabIndex={-1}
          // into a folder any file goes, as a PC's file browser puts one; elsewhere the kinds the phones take first
          accept={folder !== null || card ? undefined : CONTENT_ACCEPT}
          aria-label={`Files for ${folder?.held.words ?? (card ? "the memory card" : "the phone")}`}
          onChange={(e) => {
            const files = Array.from(e.target.files ?? []);
            e.target.value = "";
            if (files.length === 0) return;
            if (card) void store.getState().addToCard(f.phone, folder, files);
            else store.getState().addFiles(folder, files);
          }}
        />
      )}
    </>
  );
}
