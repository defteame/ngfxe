// SPDX-License-Identifier: MPL-2.0
// The status bar's line for who first reaches a phone's keyboard on a computer (`./useTypeHint.ts` says when): as much
// of its words as the room holds whole, and the way to all the keys.

import { Button } from "@ngfxe/ui-kit/components/button";
import type { TypeWords } from "../../../model/input/typeWords";
import { useAppStore } from "../../../store/context";

export function TypeHint({ words: { type, buttons } }: { words: TypeWords }) {
  const store = useAppStore();
  return (
    <span className="@container min-w-0 grow overflow-hidden">
      <span className="flex items-center gap-1.5 text-foreground">
        <span className="min-w-0 truncate text-muted-foreground" data-hint-words="">
          <span className="@[14rem]:hidden">Just type.</span>
          <span className="hidden @[14rem]:inline">{type}</span>
          {buttons === null ? null : <span className="hidden @[30rem]:inline"> {buttons}</span>}
        </span>
        <Button
          variant="ghost"
          size="bar"
          onClick={() => {
            store.getState().setMenu(true, "keyboard");
          }}
        >
          All keys
        </Button>
      </span>
    </span>
  );
}
