// SPDX-License-Identifier: MPL-2.0
// The phone's bar on a phone's window (`docs/architecture/ui.md`, the shells): one finger-high line at the glass's own
// foot, over the home indicator's room. At its start the running phone's live status (`../meters/StatusItems.tsx`: the
// speed, the network and the sound, the camera and microphone while in use and *Not saved*, the machine time and cell name
// where there is room; each opens its section), then after a rule the phone's controls and the bar's toggle
// (`./BarToggle.tsx`): what both hold, and in which order, is the registries' for every phone (`../registry/bar.ts`), and
// how long each item is `../../../shared/layout/line.ts`'s. The status's place is the toasts' band: what
// needs the person (an error, an answer to their act, the sound not heard) is a toast over it
// (`../../../app/Toasts.tsx`), never over the keys or the bar's controls; other news is read out.
//
// It never moves on the glass: on a page that lies on its side the same bar stands along the side that is the glass's
// foot (`../../../shared/layout/rail.ts`), as wide as it is high under the stage, its items in the same order, sign over
// word, turned to be read (`./PhoneBar.module.css`).
//
// Hidden (the toggle, kept), the bar gives its room to the stage but for the home indicator's safe area: its face slides
// out of the window (the kit's `Stow`, inert while away) and only the toggle's tab stays, over the stage's corner
// (`./BarTab.tsx`).

import { useCallback, useRef } from "react";

import { Stow } from "@ngfxe/ui-kit/components/motion";
import { cn } from "@ngfxe/ui-kit/utils";
import { BAR_LENGTHWISE, BAR_HEIGHT } from "../../../shared/layout/barHeights";
import { useFloatProfile, useMeasureFloater } from "../../../shared/layout/occluders";
import { lineStyle } from "../../../shared/layout/line";
import { useRail } from "../../../shared/layout/rail";
import { useApp } from "../../../store/context";
import { useNotice } from "./DesktopStatusBar";
import { failed, soundOut } from "../../../model/status/status";
import { StatusItems } from "../meters/StatusItems";
import type { StageControl } from "../registry/stage";
import { BarSep, DiagSlot } from "../../chrome";
import { BarTab } from "./BarTab";
import { useBarStowed } from "./BarToggle";
import styles from "./PhoneBar.module.css";
import { StageItem } from "./StageItem";
import { usePhoneLine } from "./usePhoneLine";
import { rowBand, useToastBand } from "../stage/toastBands";

/** The bar where it stands: its room, its face and the face's one line of items. A rail at the right has its start at the page's foot, one at the left at its head: the
 *  glass's left end either way. */
const FORM = {
  foot: {
    room: BAR_HEIGHT.line,
    stowed: BAR_HEIGHT.lineStowed,
    face: "inset-x-0 bottom-0",
    ground: "pr-(--safe-right) pb-(--safe-bottom) pl-(--safe-left) hairline-t",
    items: "h-control pl-(--line-start)",
  },
  right: {
    ...BAR_LENGTHWISE,
    face: "inset-y-0 right-0",
    ground: "pt-(--safe-top) pr-(--rail-pad) hairline-l",
    items: "h-full w-control mx-auto flex-col-reverse gap-(--line-gap) pb-[max(0.875rem,var(--safe-bottom))]",
  },
  left: {
    ...BAR_LENGTHWISE,
    face: "inset-y-0 left-0",
    ground: "pb-(--safe-bottom) pl-(--rail-pad) hairline-r",
    items: "h-full w-control mx-auto flex-col gap-(--line-gap) pt-[max(0.875rem,var(--safe-top))]",
  },
} as const;

/** The phone's bar, `controls` at its end, those that stay in the tab that does. */
export function PhoneStatusLine({ controls = [] }: { controls?: readonly StageControl[] }) {
  const notice = useNotice();
  const rail = useRail();
  const at = FORM[rail ?? "foot"];
  const phone = useApp((s) => s.phone);
  const shape = usePhoneLine();
  const dsp = useApp((s) => s.dsp);
  const soundHeld = useApp((s) => s.soundHeld);
  const stowed = useBarStowed();
  // the toasts' band along the meters (`../stage/toastBands.ts`), under the stage only (a rail has no room for words:
  // the stage takes the toasts)
  const row = useRef<HTMLElement>(null);
  const band = useRef<HTMLDivElement>(null);
  // hidden, the row is the safe area's alone: the band stays where the bar stood, at the tab's place
  const tab = useRef<HTMLDivElement>(null);
  // the tab floats over the stage's corner: its part over the stage is measured, so "as large as fits" keeps keys clear
  // of it
  const overStage = useCallback(
    (e: HTMLElement) =>
      rail === null
        ? { w: e.offsetWidth, h: e.offsetHeight - (row.current?.offsetHeight ?? 0) }
        : { w: e.offsetWidth - (row.current?.offsetWidth ?? 0), h: e.offsetHeight },
    [rail],
  );
  useMeasureFloater(tab, useFloatProfile(), "tab", stowed, overStage);
  useToastBand("bottom", (rest) =>
    rail === null ? rowBand(band.current, stowed ? tab.current : row.current, rest) : null,
  );
  const drawn = (stays: boolean) =>
    controls
      .filter((c) => (c.stays ?? false) === stays)
      .map((c) => (phone ? <StageItem key={c.id} control={c} phone={phone} compact={false} place="bar" /> : null));
  // the bar's room: hidden, the safe area's alone (the stage takes the rest); face and tab stand at the glass's foot at
  // the bar's height either way, the face sliding away, the tab staying. Hidden, the face's box takes no press (a press
  // there is the stage's)
  return (
    <footer
      ref={row}
      className={cn(
        stowed ? at.stowed : at.room,
        "relative shrink-0 bg-stage text-note text-muted-foreground select-none",
        styles.bar,
        rail !== null && styles.rail,
      )}
      style={lineStyle(shape)}
      data-status-line=""
      data-rail={rail ?? undefined}
      data-stowed={stowed ? "" : undefined}
    >
      <Stow
        shown={!stowed}
        edge={rail ?? "bottom"}
        className={cn(at.room, "absolute", at.face, stowed && "pointer-events-none")}
      >
        <div className={cn("flex size-full flex-col bg-background", at.ground)}>
          <div className={cn("flex items-center", at.items)}>
            <div
              ref={band}
              className="flex min-h-0 min-w-0 flex-1 items-center self-stretch overflow-hidden"
              data-toast-band=""
            >
              {/* the live status, always: what needs the person is a toast over it */}
              {phone ? (
                <StatusItems
                  status={phone.status}
                  dsp={dsp}
                  shape={shape}
                  sound={soundOut(phone.status, phone.options.sound, soundHeld)}
                  failed={failed(phone.state)}
                  place="line"
                />
              ) : null}
            </div>
            {/* a development build's diagnostics mark: outside the toasts' band, before the controls */}
            <DiagSlot />
            {/* the bar's one rule: the status before it, the controls after */}
            <BarSep across={rail !== null} />
            <div
              role="group"
              aria-label="The phone's controls"
              className="flex shrink-0 items-center text-foreground"
              data-phone-controls="bar"
            >
              {drawn(false)}
            </div>
            {/* the toggle's place on the face, under its tab */}
            <span aria-hidden="true" className="shrink-0" data-bar-end="" />
          </div>
        </div>
      </Stow>
      <BarTab ref={tab} away={stowed}>
        {drawn(true)}
      </BarTab>
      <div className="sr-only" role="status" aria-live="polite">
        {notice?.text ?? ""}
      </div>
    </footer>
  );
}
