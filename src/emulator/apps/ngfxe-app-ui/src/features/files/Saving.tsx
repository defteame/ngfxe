// SPDX-License-Identifier: MPL-2.0
// A save, an export or a delete under way, at the browser's foot and in *Export all content…*: how far it has come, what it
// waits for, and Cancel.

import { Button } from "@ngfxe/ui-kit/components/button";
import { Progress } from "@ngfxe/ui-kit/components/form";

import { savingWords, waitingWords } from "../../model/files/words";
import { useAppStore } from "../../store/context";
import type { FilesBusy } from "../../store/state";

export function Saving({ phone, busy }: { phone: string; busy: FilesBusy }) {
  const store = useAppStore();
  const doing = busy.what === "delete" ? "Deleting" : "Saving";
  const words = busy.of === 0 ? "Getting the files…" : savingWords(busy, doing);
  const waits = busy.why ?? waitingWords(busy.waiting);
  return (
    <div className="flex flex-col gap-1.5" data-files-saving={busy.what}>
      <div className="flex items-center gap-3">
        <p className="min-w-0 flex-1 text-body tabular-nums" role="status">
          {words}
        </p>
        <Button
          variant="outline"
          size="sm"
          onClick={() => {
            store.getState().cancelFiles(phone);
          }}
        >
          Cancel
        </Button>
      </div>
      <Progress aria-label={doing} aria-valuetext={words} value={busy.of === 0 ? 0 : (busy.done / busy.of) * 100} />
      {waits === null ? null : <p className="text-note wrap-anywhere text-muted-foreground">{waits}</p>}
    </div>
  );
}
