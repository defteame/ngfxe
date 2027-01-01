// SPDX-License-Identifier: MPL-2.0
// The status bar of Home, a model's page and the Skins page: the app's line. It stands only while it has something to
// say (the core's news, Loading…, an error, a storage that doesn't answer, a development build's diagnostics mark), at
// every window: at the window's foot then, over the room the page keeps there all the while
// (`../../shared/layout/barHeights.ts`'s `STATUS_ROOM`), so nothing above it moves (`docs/architecture/ui.md`).

import { useRef } from "react";

import { keepDesignators } from "@ngfxe/ui-kit/components/designators";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import { cn } from "@ngfxe/ui-kit/utils";
import { DiagSlot, StatusBar, useDiagMarked } from "../chrome";
import { STORAGE_SILENT } from "../../model/status/storageWords";
import { BAR_HEIGHT } from "../../shared/layout/barHeights";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { useApp } from "../../store/context";

/** The status bar's line: the core's news or error (what ngfxe keeps is *Settings › Storage…*'s); at its end a
 *  development build's diagnostics mark (`../chrome/DiagSlot.tsx`). While the browser's storage doesn't answer, what
 *  helps stands there instead, whole: whatever the line had to say waits for that storage (a phone's Start says
 *  *Loading LLE…*, for good), and the page may be scrolled anywhere. On a phone's window the news and the errors stand
 *  whole too: a finger has no tooltip to read the rest in. */
export function HomeStatusLine() {
  const message = useApp((s) => s.message);
  const busy = useApp((s) => s.scanning);
  const silent = useApp((s) => s.storageSilent);
  const bar = useRef<HTMLElement>(null);
  const marked = useDiagMarked(bar);
  const { phoneShaped } = useShellLayout();
  const whole = silent || (phoneShaped && message !== null);
  return (
    <StatusBar
      ref={bar}
      over
      away={!silent && !message && !busy && !marked}
      className={cn(whole && BAR_HEIGHT.statusGrows)}
    >
      <div
        role="status"
        aria-live="polite"
        className={cn("flex min-w-0 flex-1 items-center gap-2 pr-2.5", whole ? "py-0.5" : "truncate")}
      >
        {busy && !silent ? <Spinner size="note" /> : null}
        {silent ? (
          <span className="font-medium text-pretty text-warning" data-storage-silent="">
            {STORAGE_SILENT}
          </span>
        ) : message ? (
          <span
            className={cn(
              message.error ? "font-medium text-destructive" : "text-foreground",
              whole && "min-w-0 text-pretty wrap-anywhere",
            )}
            title={message.text}
          >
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
