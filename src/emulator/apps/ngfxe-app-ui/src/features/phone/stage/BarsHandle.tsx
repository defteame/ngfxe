// SPDX-License-Identifier: MPL-2.0
// What brings the bars back in full screen, where they come back: on a phone's window the hidden bar's own tab
// (`../shell/BarTab.tsx`, `corner`), else a pill at the stage's top edge, a target tall, in its middle, or in its left
// corner (`aside`) where a key is under the middle (`../../../model/skin/scene.ts`'s `handleBox`). The same over the whole
// phone and over its large display.

import { ChevronUpIcon } from "lucide-react";
import { useRef } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";

import { overStage, useFloatProfile, useMeasureFloater } from "../../../shared/layout/occluders";
import { useRail } from "../../../shared/layout/rail";
import { useAppStore } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import { BarTab } from "../shell/BarTab";
import { HeldBadge } from "../shell/HeldBadge";

/** `unseen`: the notices held meanwhile, counted on it; `show` brings the bars back. */
export function BarsHandle({
  at,
  unseen,
  show,
}: {
  at: "corner" | "aside" | "middle";
  unseen: number;
  show: () => void;
}) {
  const store = useAppStore();
  const ui = usePhoneUi();
  const rail = useRail();
  const corner = at === "corner";
  const tab = useRef<HTMLDivElement>(null);
  const pill = useRef<HTMLButtonElement>(null);
  const profile = useFloatProfile();
  useMeasureFloater(tab, profile, "handle", corner, overStage);
  useMeasureFloater(pill, profile, "handle", !corner);
  const words = unseen > 0 ? `Show bars (${String(unseen)} new ${unseen === 1 ? "notice" : "notices"})` : "Show bars";
  const own = {
    "aria-label": words,
    "data-bars-handle": "",
    "data-bars-handle-at": at,
    onClick: (e: { detail: number }) => {
      show();
      // notices held: the menu opens on them (they stand at its top)
      if (unseen > 0) store.getState().setMenu(true);
      else if (e.detail > 0) ui.focusStage();
    },
  };
  if (corner)
    return (
      <BarTab ref={tab} away over>
        <Tip tip={words} side="left">
          <Button variant="ghost" size="icon-bar" {...own}>
            <ChevronUpIcon
              aria-hidden="true"
              className={rail === null ? undefined : rail === "right" ? "-rotate-90" : "rotate-90"}
            />
            {unseen > 0 ? <HeldBadge n={unseen} className="-top-2 -left-2" /> : null}
          </Button>
        </Tip>
      </BarTab>
    );
  return (
    <Tip tip={words} side="bottom">
      <button
        ref={pill}
        type="button"
        className={cn(
          interactive({ focus: "inside", icon: "xs" }),
          "group absolute top-0 z-(--z-chrome) flex min-h-target w-16 items-start justify-center rounded-b-md pt-1.5",
          at === "aside" ? "left-(--chrome-inset)" : "left-1/2 -translate-x-1/2",
        )}
        {...own}
      >
        <span
          aria-hidden="true"
          className={cn(
            "h-1.5 rounded-full bg-faint-foreground shadow-thumb transition-colors duration-(--dur-fast) group-hover:bg-muted-foreground group-active:bg-foreground",
            unseen > 0 ? "w-7" : "w-10",
          )}
        />
        {/* the held notices' count, within the handle's box (no key under it) */}
        {unseen > 0 ? <HeldBadge n={unseen} className="static ml-1.5" /> : null}
      </button>
    </Tip>
  );
}
