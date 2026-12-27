// SPDX-License-Identifier: MPL-2.0
// *Export phone instance…*: the phone as one file, to import again. What it did goes along unless it is left out (to give the
// phone to someone else): its snapshots and replays keep files deleted since. Its memory keeps some too, always, and it says so.
// A running phone whose files its browser deleted is exported from what it still holds: no tick, and what is not in the file
// is said. In a browser the dialog stays until the file has come, saying so: it may take a while.

import { useEffect, useId, useRef, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { CheckRow } from "@ngfxe/ui-kit/components/form-row";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import {
  EXPORT_INSTANCE,
  HOLDS_HISTORY,
  instanceHolds,
  LEAVE_HISTORY,
  NO_CARD_OUT,
  NO_HISTORY,
  recoverable,
} from "../../model/files/words";
import { hostCan } from "../../store/can";
import { useApp, useAppStore } from "../../store/context";
import { cardOf } from "../../store/phones";

function Instance({ phone, open, onClose }: { phone: string; open: boolean; onClose: () => void }) {
  const store = useAppStore();
  const name = useApp((s) => cardOf(s, phone === "" ? (s.phone?.key ?? null) : phone)?.name ?? "");
  // it runs, its files deleted by its browser
  const gone = useApp((s) => (phone === "" || phone === s.phone?.key) && s.phone?.status.files_gone === true);
  // its memory cards, the one in it and the one taken out: both go along, the second from its file
  const slot = useApp((s) => cardOf(s, phone === "" ? (s.phone?.key ?? null) : phone)?.card_slot);
  const cards = (slot?.card === undefined ? 0 : 1) + (slot?.out === undefined || gone ? 0 : 1);
  const asks = useApp((s) => hostCan(s, "host_dialogs"));
  const [without, setWithout] = useState(false);
  const [busy, setBusy] = useState(false);
  // closed meanwhile, the export goes on: its end closes nothing opened since
  const shown = useRef(open);
  useEffect(() => {
    shown.current = open;
  }, [open]);
  const run = async () => {
    // a host's own save dialog says the rest
    if (asks) onClose();
    else setBusy(true);
    await store.getState().exportPhone(phone, { history: !without && !gone });
    if (!asks && shown.current) onClose();
  };
  const said = useId();
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={EXPORT_INSTANCE}
      description={instanceHolds(name === "" ? "The phone" : name, cards)}
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            {busy ? "Close" : "Cancel"}
          </Button>
          <Button
            data-export-instance-run=""
            loading={busy}
            onClick={() => {
              if (!busy) void run();
            }}
          >
            {busy ? "Exporting…" : asks ? "Export…" : "Export"}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-1" data-export-instance="">
        {gone ? (
          <p className="text-body" data-no-history="">
            {slot?.out === undefined ? NO_HISTORY : `${NO_HISTORY} ${NO_CARD_OUT}`}
          </p>
        ) : (
          <CheckRow
            checked={without}
            disabled={busy}
            aria-describedby={said}
            data-without-history=""
            onCheckedChange={(on) => {
              setWithout(on === true);
            }}
          >
            {LEAVE_HISTORY}
          </CheckRow>
        )}
        <p id={said} className="text-note text-muted-foreground">
          {without || gone ? recoverable(cards) : `${HOLDS_HISTORY} ${recoverable(cards)}`}
        </p>
      </div>
    </Dialog>
  );
}

/** The dialog, made anew each time it opens, and kept while it closes with its own motion. */
export function InstanceDialog() {
  const store = useAppStore();
  const open = useApp((s) => s.instanceOpen);
  const [last, setLast] = useState<{ phone: string; turn: number; open: boolean } | null>(null);
  if (open !== null && last?.open !== true) setLast({ phone: open, turn: (last?.turn ?? 0) + 1, open: true });
  if (open === null && last?.open === true) setLast({ ...last, open: false });
  if (last === null) return null;
  return (
    <Instance
      key={last.turn}
      phone={last.phone}
      open={open !== null}
      onClose={() => {
        store.getState().showInstance(null);
      }}
    />
  );
}
