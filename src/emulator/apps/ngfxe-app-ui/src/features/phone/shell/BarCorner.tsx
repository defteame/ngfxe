// SPDX-License-Identifier: MPL-2.0
// The one control that hides the page's bars and brings them back (`docs/architecture/ui.md`, the shells), in the one
// corner it has: the end of the phone's bar at the glass's own foot, on a larger window in full screen the end of the
// status bar. It is the page's, over the bars and the stage, and the same element whether they show or not, so a finger
// has it at the same place either way. Its sign points the way the bars go, or come: it folds over as they slide, and can
// turn back anywhere on the way. What a press does is `barsOf`'s (`../../../shared/layout/shell.ts`).

import { useRef } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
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
      />
      <span className={styles.sign} aria-hidden="true" data-bar-sign="">
        <svg viewBox="0 0 16 8">
          <path d="M0 .5 8 7.5 16 .5" />
        </svg>
        {held > 0 ? <HeldBadge n={held} /> : null}
      </span>
    </div>
  );
}
