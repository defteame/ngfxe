// SPDX-License-Identifier: MPL-2.0
// The bar at the browser's foot: what is chosen, its Save and its Delete…; with nothing chosen, *Save all* of what is shown;
// while a save is under way, how far it has come and Cancel. Under personal data, its own (`./PersonalFoot.tsx`), and over it
// a read of what is shown.

import { SaveIcon, Trash2Icon, XIcon } from "lucide-react";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";

import { idsOf, type Listed } from "../../model/files/apps";
import { fileMark, listOf, tally } from "../../model/files/listing";
import { filesSize, onCard } from "../../model/files/memoryCard";
import { countAt, saveAllWords, saveSomeWords } from "../../model/files/words";
import { useAppStore } from "../../store/context";
import { ListReading } from "./ListReading";
import { PersonalFoot } from "./PersonalFoot";
import { Saving } from "./Saving";
import { holdsAt, readAt, savingAtFoot, type Files } from "./useFiles";

/** The bar's content, where there is any (`hasFoot`). */
export function FilesFoot({ f }: { f: Files }) {
  const store = useAppStore();
  if (f.busy !== null && savingAtFoot(f)) return <Saving phone={f.phone} busy={f.busy} />;
  const list = listOf(f.place);
  if (list !== null) {
    const read = holdsAt(f) ? readAt(f) : null;
    return (
      <div className="flex flex-col gap-3">
        {read === null ? null : <ListReading f={f} list={list} read={read} />}
        <PersonalFoot f={f} />
      </div>
    );
  }
  const save = (rows: readonly Listed[]) => {
    void store.getState().saveFiles(f.phone, idsOf(rows));
  };
  if (f.chosen.size > 0) {
    const chosen = f.listing.files.filter((x) => f.chosen.has(fileMark(x)));
    return (
      <div className="flex items-center gap-2" data-files-chosen={chosen.length}>
        <p className="min-w-0 flex-1 text-body tabular-nums" role="status">
          <span className="whitespace-nowrap">{chosen.length} chosen ·</span>{" "}
          <span className="whitespace-nowrap">{filesSize(tally(chosen).bytes)}</span>
        </p>
        {chosen.some(f.deletable) ? (
          <Tip tip="Delete…">
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Delete…"
              disabled={f.busy !== null || f.cardBusy}
              data-delete-chosen=""
              onClick={() => {
                f.askDelete(chosen);
              }}
            >
              <Trash2Icon />
            </Button>
          </Tip>
        ) : null}
        <Tip tip="Clear the choice">
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Clear the choice"
            onClick={() => {
              f.choose(new Set());
            }}
          >
            <XIcon />
          </Button>
        </Tip>
        <Button
          size="sm"
          disabled={f.busy !== null || f.cardBusy}
          data-save-chosen=""
          onClick={() => {
            save(chosen);
          }}
        >
          <SaveIcon /> {saveSomeWords(f.place, chosen.length, f.asks)}
        </Button>
      </div>
    );
  }
  const { files, bytes } = tally(f.listing.within);
  return (
    <div className="flex items-center gap-3">
      <p className="min-w-0 flex-1 text-note text-muted-foreground tabular-nums">
        {/* where the phone's own files are missing, a long list would pass for all of them */}
        {`${countAt(f.place, files)}${f.unread && f.listing.within.every(onCard) ? " on the card" : ""} · ${filesSize(bytes)}`}
      </p>
      <Button
        size="sm"
        // nothing saved while the memory card is changed (its phone off for it)
        disabled={f.busy !== null || f.cardBusy}
        data-save-all=""
        onClick={() => {
          save(f.listing.within);
        }}
      >
        <SaveIcon /> {saveAllWords(f.asks)}
      </Button>
    </div>
  );
}
