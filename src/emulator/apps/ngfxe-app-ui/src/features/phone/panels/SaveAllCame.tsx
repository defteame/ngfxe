// SPDX-License-Identifier: MPL-2.0
// *Save all* over the files the running phone sent (`Received.tsx`): in the card's heading, or in the list's own.

import { SaveIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";

import { isHere } from "../../../model/content/came";
import { saveAllWords } from "../../../model/files/words";
import { hostCan } from "../../../store/can";
import { useApp, useAppStore } from "../../../store/context";

/** *Save all* for the files that are here and not saved yet; none for fewer than two. */
export function SaveAllCame() {
  const store = useAppStore();
  const files = useApp((s) => s.content.came?.files);
  const saved = useApp((s) => s.content.savedCame);
  const asks = useApp((s) => hostCan(s, "host_dialogs"));
  const busy = useApp((s) => s.phoneFiles[""]?.busy != null);
  const here = (files ?? []).filter((f) => isHere(f) && !saved.has(f.id));
  if (here.length < 2) return null;
  return (
    <Button
      variant="outline"
      size="xs"
      disabled={busy}
      data-save-all-came=""
      onClick={() => {
        void store.getState().saveReceived(here.map((f) => f.id));
      }}
    >
      <SaveIcon /> {saveAllWords(asks)}
    </Button>
  );
}
