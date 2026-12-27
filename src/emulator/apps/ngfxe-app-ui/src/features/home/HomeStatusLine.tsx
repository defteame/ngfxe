// SPDX-License-Identifier: MPL-2.0
// The status bar of Home, a model's page and the Skins page: the app's line. It stands only while it has something to
// say (the core's news, Loading…, an error, a development build's diagnostics mark), at every window: at the window's
// foot then, over the room the page keeps there all the while (`../../shared/layout/barHeights.ts`'s `STATUS_ROOM`), so
// nothing above it moves (`docs/architecture/ui.md`).

import { useRef } from "react";

import { keepDesignators } from "@ngfxe/ui-kit/components/designators";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import { DiagSlot, StatusBar, useDiagMarked } from "../chrome";
import { useApp } from "../../store/context";

/** The status bar's line: the core's news or error (what ngfxe keeps is *Settings › Storage…*'s); at its end a
 *  development build's diagnostics mark (`../chrome/DiagSlot.tsx`). */
export function HomeStatusLine() {
  const message = useApp((s) => s.message);
  const busy = useApp((s) => s.scanning);
  const bar = useRef<HTMLElement>(null);
  const marked = useDiagMarked(bar);
  return (
    <StatusBar ref={bar} over away={!message && !busy && !marked}>
      <div role="status" aria-live="polite" className="flex min-w-0 flex-1 items-center gap-2 truncate">
        {busy ? <Spinner size="note" /> : null}
        {message ? (
          <span className={message.error ? "font-medium text-destructive" : "text-foreground"} title={message.text}>
            {keepDesignators(message.text)}
          </span>
        ) : busy ? (
          <span className="truncate">Loading…</span>
        ) : null}
      </div>
      <DiagSlot />
    </StatusBar>
  );
}
