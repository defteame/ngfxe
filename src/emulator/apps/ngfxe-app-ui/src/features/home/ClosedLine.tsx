// SPDX-License-Identifier: MPL-2.0
// Home's line for a page its browser closed while a phone ran (`../../store/closedPage.ts`): what happened, and the
// phone's Start, the same start as its row's in the list. Its × takes it away, as any phone's start does; a later load
// does not say it again. A card of Home's notes, first among them.

import { useApp, useAppStore } from "../../store/context";
import { cardOf } from "../../store/phones";
import { HomeNote } from "./HomeNote";
import { HomeNoteButton } from "./HomeNoteButton";

export function ClosedLine() {
  const store = useAppStore();
  const key = useApp((s) => s.closedPhone);
  const name = useApp((s) => cardOf(s, s.closedPhone)?.name);
  const waiting = useApp((s) => s.waiting !== null && s.selected === s.closedPhone);
  const starts = useApp((s) => s.starting !== null && s.starting.key === s.closedPhone);
  const busy = useApp((s) => s.dspBusy || s.starting !== null);
  if (key === null || name === undefined) return null;
  return (
    <HomeNote
      data-closed-page=""
      action={
        <HomeNoteButton
          disabled={busy && !starts}
          loading={waiting || starts}
          aria-label={starts ? `Starting ${name}…` : undefined}
          onClick={() => {
            if (!waiting && !starts) void store.getState().startPhone(key);
          }}
        >
          <span className="truncate">{starts ? "Starting…" : `Start ${name}`}</span>
        </HomeNoteButton>
      }
      close={`Close the note about ${name}`}
      onClose={() => {
        store.getState().dismissClosed();
      }}
    >
      The browser closed this page while {name} was running.
    </HomeNote>
  );
}
