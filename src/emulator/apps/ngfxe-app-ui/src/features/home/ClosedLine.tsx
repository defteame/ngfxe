// SPDX-License-Identifier: MPL-2.0
// Home's line for a page its browser closed while a phone ran (`../../store/closedPage.ts`): what happened, and the
// phone's Start, the same start as its row's in the list. Its × takes it away, as any phone's start does; a later load
// does not say it again. A card of Home's notes, first among them.

import { InfoIcon, XIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";

import { useApp, useAppStore } from "../../store/context";
import { cardOf } from "../../store/phones";

export function ClosedLine() {
  const store = useAppStore();
  const key = useApp((s) => s.closedPhone);
  const name = useApp((s) => cardOf(s, s.closedPhone)?.name);
  const waiting = useApp((s) => s.waiting !== null && s.selected === s.closedPhone);
  const starts = useApp((s) => s.starting !== null && s.starting.key === s.closedPhone);
  const busy = useApp((s) => s.dspBusy || s.starting !== null);
  if (key === null || name === undefined) return null;
  return (
    <div
      className="flex items-start gap-x-2.5 gap-y-2 rounded-lg border bg-card px-4 py-2.5 text-body @max-[40rem]/page:flex-wrap @[40rem]/page:items-center"
      role="status"
      data-closed-page=""
    >
      <span className="flex h-(--text-body--line-height) shrink-0 items-center" aria-hidden="true">
        <InfoIcon className="size-icon-sm text-muted-foreground" />
      </span>
      <span className="min-w-0 flex-1 text-pretty text-foreground" data-words="">
        The browser closed this page while {name} was running.
      </span>
      {/* under the words on a phone, its × beside them */}
      <Button
        size="sm"
        className="min-w-0 @max-[40rem]/page:order-last @max-[40rem]/page:w-full"
        disabled={busy && !starts}
        loading={waiting || starts}
        aria-label={starts ? `Starting ${name}…` : undefined}
        onClick={() => {
          if (!waiting && !starts) void store.getState().startPhone(key);
        }}
      >
        <span className="truncate">{starts ? "Starting…" : `Start ${name}`}</span>
      </Button>
      {/* centred on the first line, not making it taller, as the next card's is */}
      <span className="flex h-(--text-body--line-height) shrink-0 items-center">
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Dismiss"
          onClick={() => {
            store.getState().dismissClosed();
          }}
        >
          <XIcon />
        </Button>
      </span>
    </div>
  );
}
