// SPDX-License-Identifier: MPL-2.0
// A snapshot of another version, or of the phone's other DSP, that did not load into the running phone: why, and a new
// phone made from the memory in it. The phone runs on behind it, whatever is chosen; a start refused for the same reason
// is the failure view's (`./Failure.tsx`).

import { useRef, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { oldSnapshotWords } from "../../../model/status/status";
import { useApp, useAppStore } from "../../../store/context";
import { dspBack } from "../../../store/phones";

export function OldSnapshotDialog({ focusStage }: { focusStage: () => void }) {
  const store = useAppStore();
  const old = useApp((s) => (s.phone === null ? null : s.oldSnapshot));
  const back = useApp((s) => dspBack(s, s.oldSnapshot));
  const make = useRef<HTMLButtonElement>(null);
  // a phone being made from it
  const [making, setMaking] = useState(false);
  if (old === null) return null;
  const act = store.getState;
  return (
    <Dialog
      open
      onClose={() => {
        act().closeOldSnapshot();
      }}
      onCloseFocus={focusStage}
      title="This snapshot can't be loaded"
      initialFocus={() => make.current}
      footer={
        <>
          <Button
            variant="outline"
            onClick={() => {
              act().closeOldSnapshot();
            }}
          >
            Cancel
          </Button>
          <Button
            ref={make}
            loading={making}
            onClick={() => {
              if (making) return;
              setMaking(true);
              void act()
                .phoneFromSnapshot()
                .finally(() => {
                  setMaking(false);
                });
            }}
          >
            Make a phone from it
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <Callout variant="warning" role="alert">
          {oldSnapshotWords(old, back)}
        </Callout>
        <p className="text-body text-muted-foreground">This phone runs on as it is.</p>
      </div>
    </Dialog>
  );
}
