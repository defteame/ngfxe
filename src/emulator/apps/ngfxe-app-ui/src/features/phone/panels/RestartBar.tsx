// SPDX-License-Identifier: MPL-2.0
// The restart card while the running phone's changes wait for a restart: "Restart to apply 2 changes", up to two named
// with their new values ("Memory: not kept") and how many more, then Discard and Restart now (the phone started again
// from its memory). The Configuration section holds it at its top, in sight while it scrolls (`inline`); the stage
// holds a copy beside the phone while no Configuration is in sight (`../stage/StageArea.tsx`'s cards).

import { RotateCwIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { cn } from "@ngfxe/ui-kit/utils";
import { changeWords, formOrder } from "../../../model/options/summary";
import { useApp, useAppStore } from "../../../store/context";
import { itemOf } from "../../../store/phones";
import { menuShown } from "../../../store/ui";

/** How many changes the card names; the rest are counted. */
const NAMED = 2;

export function RestartBar({ inline = false }: { inline?: boolean }) {
  const store = useAppStore();
  const pending = useApp((s) => s.pending);
  const options = useApp((s) => s.phone?.options ?? null);
  const dsp = useApp((s) => s.dsp);
  // the stage's copy stands back while the Configuration, with its own, is in sight
  const configShown = useApp((s) => menuShown(s.menu) && s.menu.section === "config");
  const ids = [...Object.keys(pending.options), ...(pending.dsp !== null ? ["dsp"] : [])].sort(formOrder);
  if (ids.length === 0 || (!inline && configShown)) return null;
  const value = options === null ? null : { ...options, ...pending.options };
  const changes = [
    ...new Set(
      ids.map((i) => (value === null ? null : changeWords(i, value, pending.dsp ?? dsp)) ?? itemOf(i)?.label ?? i),
    ),
  ];
  const n = changes.length;
  const more = n - NAMED;
  const act = store.getState;
  return (
    <div
      // the stage's copy is the live region; the section's has the same words where the person is
      {...(inline ? { role: "group" } : { role: "status" })}
      aria-label="Restart needed"
      className={cn(
        "flex flex-col gap-2 rounded-lg border border-warning/30 p-3 text-body",
        inline
          ? "sticky top-0 z-(--z-raised) bg-[color-mix(in_oklab,var(--warning)_6%,var(--menu-well))]"
          : "pointer-events-auto bg-popover text-popover-foreground shadow-menu",
      )}
      data-restart-bar={inline ? "inline" : "stage"}
      // on the stage, toasts keep clear of it (the kit's lane)
      data-toast-clear={inline ? undefined : ""}
    >
      <div className="flex flex-col gap-0.5">
        <span className="flex items-center gap-2 font-strong">
          <span className="size-2 shrink-0 rounded-full bg-warning" aria-hidden="true" />
          Restart to apply {n === 1 ? "1 change" : `${n} changes`}
        </span>
        <ul className="flex flex-col pl-4 text-note text-muted-foreground" data-restart-changes="">
          {changes.slice(0, NAMED).map((c) => (
            <li key={c}>{c}</li>
          ))}
          {more > 0 ? <li>and {more} more</li> : null}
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
