// SPDX-License-Identifier: MPL-2.0
// The one control that hides the page's bars and brings them back (`docs/architecture/ui.md`, the shells), in the one
// corner it has: the end of the phone's bar at the glass's own foot, on a larger window in full screen the end of the
// status bar. It is the page's, over the bars and the stage, and the same element whether they show or not, so a finger
// has it at the same place either way; its sign points the way the bars go. What a press does is `barsOf`'s
// (`../../../shared/layout/shell.ts`).

import { ChevronDownIcon, ChevronLeftIcon, ChevronRightIcon } from "lucide-react";
import { useRef } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Turn } from "@ngfxe/ui-kit/components/motion";
import { useHeldNotices } from "@ngfxe/ui-kit/components/sonner";
import { overStage, useFloatProfile, useMeasureTab, useTabWide } from "../../../shared/layout/occluders";
import { useRail } from "../../../shared/layout/rail";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useAppStore } from "../../../store/context";
import { useBars } from "../immersive";
import { usePhoneUi } from "../PhoneUi";
import styles from "./BarCorner.module.css";
import { HeldBadge } from "./HeldBadge";

/** Its words by what a press does. */
export const BAR_WORDS = { hide: "Hide bar", show: "Show bar" } as const;

/** Its sign points the way the bar goes: out of the glass at its foot. */
const AWAY = { foot: ChevronDownIcon, right: ChevronRightIcon, left: ChevronLeftIcon } as const;

export function BarCorner() {
  const store = useAppStore();
  const ui = usePhoneUi();
  const { shown, arrow, kept } = useBars();
  const { phoneWindow } = useShellLayout();
  const at = useRail() ?? "foot";
  // the notices held while there was no bar, counted here until the bar's own App button does
  const { unseen } = useHeldNotices();
  const held = shown ? 0 : unseen;
  const wide = useTabWide();
  const tab = useRef<HTMLDivElement>(null);
  useMeasureTab(tab, useFloatProfile(), arrow && !shown, overStage);
  if (!arrow) return null;
  const words = BAR_WORDS[shown ? "hide" : "show"];
  const Away = AWAY[at];
  return (
    <div
      ref={tab}
      className={styles.corner}
      data-bar-corner=""
      data-at={at}
      data-row={phoneWindow ? "phone" : "status"}
      data-away={shown ? undefined : ""}
      data-wide={!shown && wide ? "" : undefined}
      // no notice of the page's lies over it
      data-toast-clear=""
    >
      <Button
        variant="ghost"
        size="icon-bar"
        aria-label={held > 0 ? `${words} (${String(held)} new ${held === 1 ? "notice" : "notices"})` : words}
        aria-expanded={shown}
        data-bar-toggle=""
        onClick={(e) => {
          store.getState().sayBars(!shown, kept);
          // a pointer's press leaves the keyboard to the phone
          if (e.detail > 0) ui.focusStage();
        }}
      >
        <Turn turned={!shown}>
          <Away aria-hidden="true" />
        </Turn>
        {held > 0 ? <HeldBadge n={held} className="-top-2 -left-2" /> : null}
      </Button>
    </div>
  );
}
