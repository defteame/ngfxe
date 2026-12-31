// SPDX-License-Identifier: MPL-2.0
// The one control that hides the page's bars and brings them back (`docs/architecture/ui.md`, the shells), in the one
// corner it has: the end of the phone's bar at the glass's own foot, on a larger window in full screen the end of the
// status bar. It is the page's, over the bars and the stage, and the same element whether they show or not, so a finger
// has it at the same place either way. Its sign points the way the bars go, or come: it folds over as they slide, and can
// turn back anywhere on the way. What a press does is `barsOf`'s (`../../../shared/layout/shell.ts`).
//
// Hidden along the left side of a page it takes a strip of that side, or lies along the page's foot under the phone's keys
// where the phone is larger so (`useTabLies`). The place where it was pressed is its own then for as long as a second
// press takes.
//
// While this device's camera or microphone is the phone's, its sign in the bar says so (`../registry/meters.tsx`). With
// the bar hidden that is said here: a mark in the live tone stands in the chevron's place, and the button's name has it.

import { CameraIcon, MicIcon } from "lucide-react";
import { useRef, type CSSProperties } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { useHeldNotices } from "@ngfxe/ui-kit/components/sonner";
import { boxOf } from "@ngfxe/ui-kit/frame";
import {
  FOOT_TAB,
  overStage,
  useFloatProfile,
  useMeasureTab,
  useTabAxis,
  useTabLies,
} from "../../../shared/layout/occluders";
import { useRail } from "../../../shared/layout/rail";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { liveWhat } from "../../../model/status/meterWords";
import { useApp, useAppStore } from "../../../store/context";
import { usePressedPlace } from "../closeup/pressedPlace";
import { useBars } from "../immersive";
import { usePhoneUi } from "../PhoneUi";
import styles from "./BarCorner.module.css";
import { HeldBadge } from "./HeldBadge";

/** Its words by what a press does. */
export const BAR_WORDS = { hide: "Hide bar", show: "Show bar" } as const;

/** Its sign, and the rim beneath it. */
const CHEVRON = "M0 .5 8 7.5 16 .5";

export function BarCorner() {
  const store = useAppStore();
  const ui = usePhoneUi();
  const { shown, arrow, kept } = useBars();
  const { phoneWindow } = useShellLayout();
  const at = useRail() ?? "foot";
  // the notices held while there was no bar, counted here until the bar's own App button does
  const { unseen } = useHeldNotices();
  const held = shown ? 0 : unseen;
  const camera = useApp((s) => !shown && s.phone !== null && s.phone.status.live_camera !== null);
  const mic = useApp((s) => !shown && s.phone !== null && s.phone.status.live_mic !== null);
  const live = liveWhat(camera, mic);
  const axis = useTabAxis();
  const moves = useTabLies() && at === "left";
  const lies = moves && !shown;
  const { place, pressed, onPointerEnter, onPointerLeave } = usePressedPlace();
  const tab = useRef<HTMLDivElement>(null);
  useMeasureTab(tab, useFloatProfile(), arrow && !shown && !lies, overStage);
  if (!arrow) return null;
  const words = BAR_WORDS[shown ? "hide" : "show"] + (live === null ? "" : `, ${live} in use`);
  return (
    <div
      ref={tab}
      className={styles.corner}
      data-bar-corner=""
      data-at={at}
      data-row={phoneWindow ? "phone" : "status"}
      data-away={shown ? undefined : ""}
      data-wide={!shown && axis !== null ? "" : undefined}
      data-lies={lies ? "" : undefined}
      style={
        (lies
          ? { "--long": `${String(FOOT_TAB.w)}px` }
          : axis === null
            ? undefined
            : { "--axis": `${String(axis)}px` }) as CSSProperties | undefined
      }
      // no notice of the page's lies over it
      data-toast-clear=""
    >
      <Button
        variant="ghost"
        size="icon-bar"
        aria-label={held > 0 ? `${words} (${String(held)} new ${held === 1 ? "notice" : "notices"})` : words}
        aria-expanded={shown}
        data-bar-toggle=""
        onPointerEnter={onPointerEnter}
        onPointerLeave={onPointerLeave}
        onClick={(e) => {
          if (moves) {
            const { x, y, width, height } = boxOf(e.currentTarget);
            pressed({ x, y, w: width, h: height });
          }
          store.getState().sayBars(!shown, kept);
          // a pointer's press leaves the keyboard to the phone
          if (e.detail > 0) ui.focusStage();
        }}
      >
        {moves && place !== null ? (
          <span
            className={styles.stillOwn}
            style={{
              left: `${String(place.x)}px`,
              top: `${String(place.y)}px`,
              width: `${String(place.w)}px`,
              height: `${String(place.h)}px`,
            }}
            data-still-own=""
          />
        ) : null}
      </Button>
      <span className={styles.sign} aria-hidden="true" data-bar-sign="">
        {live === null ? (
          <svg viewBox="0 0 16 8" className={styles.chevron}>
            <path className={styles.rim} d={CHEVRON} data-bar-rim="" />
            <path d={CHEVRON} />
          </svg>
        ) : (
          <span className={styles.live} data-live-sign={live}>
            {camera ? <CameraIcon /> : null}
            {mic ? <MicIcon /> : null}
          </span>
        )}
        {held > 0 ? <HeldBadge n={held} /> : null}
      </span>
    </div>
  );
}
