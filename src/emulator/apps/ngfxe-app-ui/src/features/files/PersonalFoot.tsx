// SPDX-License-Identifier: MPL-2.0
// The bar under a list of personal data, a conversation or the templates: how much is shown and its Save, which takes that.

import { SaveIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";

import { countIn, listOf } from "../../model/files/listing";
import { messagesWords, saveAllWords, saveWords } from "../../model/files/words";
import { useAppStore } from "../../store/context";
import { takenAt, type Files } from "./useFiles";

export function PersonalFoot({ f }: { f: Files }) {
  const store = useAppStore();
  const taken = takenAt(f);
  const list = listOf(f.place);
  if (taken === null || list === null) return null;
  const saving = f.busy?.personal === true;
  return (
    <div className="flex items-center gap-3">
      <p className="min-w-0 flex-1 text-note text-muted-foreground tabular-nums">
        {list === "messages" ? messagesWords(taken.records, taken.templates) : countIn(list, taken.records)}
      </p>
      <Button
        size="sm"
        disabled={f.busy !== null && !saving}
        loading={saving}
        data-save-personal={list}
        onClick={() => {
          if (!saving) void store.getState().saveFiles(f.phone, taken.ids, taken.personal);
        }}
      >
        <SaveIcon /> {f.place.at === "personal" ? saveAllWords(f.asks) : saveWords(false, f.asks)}
      </Button>
    </div>
  );
}
