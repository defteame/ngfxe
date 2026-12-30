// SPDX-License-Identifier: MPL-2.0
// The restart card while the running phone's changes wait for a restart (`./restartWords.ts`), with Discard and Restart
// now (the phone started again from its memory): at the top of the Configuration section, in sight while it scrolls.
// The stage says the same while no Configuration is in sight (`../stage/RestartNote.tsx`).

import { RotateCwIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { useAppStore } from "../../../store/context";
import { useRestartWords } from "./restartWords";

export function RestartBar() {
  const act = useAppStore().getState;
  const words = useRestartWords();
  if (words === null) return null;
  return (
    <div
      role="group"
      aria-label="Restart needed"
      className="sticky top-0 z-(--z-raised) flex flex-col gap-2 rounded-lg border border-warning/30 bg-[color-mix(in_oklab,var(--warning)_6%,var(--menu-well))] p-3 text-body"
      data-restart-bar="inline"
    >
      <div className="flex flex-col gap-0.5">
        <span className="flex items-center gap-2 font-strong">
          <span className="size-2 shrink-0 rounded-full bg-warning" aria-hidden="true" />
          {words.title}
        </span>
        <ul className="flex flex-col pl-4 text-note text-muted-foreground" data-restart-changes="">
          {words.named.map((c) => (
            <li key={c}>{c}</li>
          ))}
        </ul>
      </div>
      <div className="grid grid-cols-2 gap-2">
        <Button
          variant="outline"
          onClick={() => {
            act().discardPending();
          }}
        >
          Discard
        </Button>
        <Button
          onClick={() => {
            void act().restartNow();
          }}
        >
          <RotateCwIcon /> Restart now
        </Button>
      </div>
    </div>
  );
}
