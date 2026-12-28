// SPDX-License-Identifier: MPL-2.0
// What stands where a part of the page failed as it was drawn (`./PageBoundary.tsx`), in the start's card: that it did,
// and the ways on. With no phone: all phones, or the page loaded again; that the phones are kept is said only where
// nothing is still being written and no error was said. With a phone, which runs on in its worker meanwhile: its view
// drawn again first, or the phone stopped as Stop does and Home, named so, for what would ask first is part of the view
// that failed.

import { Button } from "@ngfxe/ui-kit/components/button";
import { cn } from "@ngfxe/ui-kit/utils";

import { ALL_PHONES, TO_ALL_PHONES } from "../model/home/words";
import { failed } from "../model/status/status";
import { useApp, useAppStore } from "../store/context";
import { phoneName } from "../store/phones";
import type { AppState } from "../store/state";
import { StartCard } from "./StartCard";

/** Whether every phone and image is as last kept: nothing being written, made or listed, and no error said, which a
 *  refused save is. */
function allKept(s: AppState): boolean {
  const busy =
    s.closing ||
    s.scanning ||
    s.skinKeeping ||
    s.cardBusy ||
    s.flow.busy ||
    s.storageSilent ||
    s.removing !== null ||
    s.removingImage !== null ||
    Object.keys(s.savesWaiting).length > 0;
  return !busy && !s.errorSaid;
}

/** `again` draws the failed part anew. */
export function PageFailure({ again }: { again: () => void }) {
  const store = useAppStore();
  const open = useApp((s) => s.phone !== null);
  const running = useApp((s) =>
    s.phone && !failed(s.phone.state) ? (phoneName(s, s.phone.key) ?? s.phone.face.title) : null,
  );
  const keeps = useApp((s) => s.phone?.options.keep_state === true);
  const kept = useApp(allKept);
  const words =
    running !== null
      ? `${running} is still running. ${keeps ? "Stopping it saves its memory." : "It keeps no memory when it stops."}`
      : !open && kept
        ? "Your phones are kept as they are."
        : null;
  return (
    <StartCard role="alert">
      <h1 className="font-heading text-title font-semibold tracking-tight">This page could not be shown</h1>
      {words === null ? null : <p className="text-body text-muted-foreground">{words}</p>}
      {/* beside each other where both fit, else each as wide as the card */}
      <div className={cn("grid flex-wrap gap-2", open ? "@xl/page:flex" : "@sm/page:flex")}>
        {open ? <Button onClick={again}>Show the phone again</Button> : null}
        <Button
          variant={open ? "outline" : "default"}
          onClick={() => {
            store.getState().stop(true);
            store.getState().startOver();
            again();
          }}
        >
          {running === null ? ALL_PHONES : `Stop the phone and go ${TO_ALL_PHONES}`}
        </Button>
        {open ? null : (
          <Button
            variant="outline"
            onClick={() => {
              window.location.reload();
            }}
          >
            Reload
          </Button>
        )}
      </div>
    </StartCard>
  );
}
