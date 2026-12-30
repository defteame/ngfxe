// SPDX-License-Identifier: MPL-2.0
// The phone's bar on a phone's window (`docs/architecture/ui.md`, the shells): one finger-high line at the glass's own
// foot, over the home indicator's room. At its start the running phone's live status (`../meters/StatusItems.tsx`: the
// network, the camera and microphone while in use, *Not saved* and the speed; each opens its section), at its end the
// phone's controls and the place of the bar's arrow (`./BarCorner.tsx`), and between the two what is free: what both
// hold, and in which order, is the registries' for every phone (`../registry/bar.ts`), what there is room for
// `../../../shared/layout/line.ts`'s, and one gap stands between any two neighbours (`./PhoneBar.module.css`). The
// status's place and the free room are the toasts' band: what needs the person (an error, an answer to their act, the
// sound not heard) is a toast over it (`../../../app/Toasts.tsx`), never over the keys or the bar's controls; other news
// is read out.
//
// It never moves on the glass: on a page that lies on its side the same bar stands along the side that is the glass's
// foot (`../../../shared/layout/rail.ts`), as wide as it is high under the stage, its items in the same order, sign over
// word, turned to be read (`./PhoneBar.module.css`).
//
// Hidden, the bar gives its room to the stage and the frame slides it out of the window
// (`@ngfxe/ui-kit/frame/AppFrame`); only the arrow stays, over the stage's corner.

import { useRef, type CSSProperties } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { BAR_LENGTHWISE, BAR_HEIGHT } from "../../../shared/layout/barHeights";
import { useRail } from "../../../shared/layout/rail";
import { useApp } from "../../../store/context";
import { useNotice } from "./DesktopStatusBar";
import { CAME_BACK, CAME_BACK_SHORT, failed } from "../../../model/status/status";
import { StatusItems } from "../meters/StatusItems";
import type { StageControl } from "../registry/stage";
import { barSigns, DiagSlot, useDiagMarked } from "../../chrome";
import styles from "./PhoneBar.module.css";
import { StageItem } from "./StageItem";
import { LineContext, usePhoneLine } from "./usePhoneLine";
import { rowBand, useToastBand } from "../stage/toastBands";

/** The bar where it stands: its room, its ground and its one line of items. A rail at the right has its start at the
 *  page's foot, one at the left at its head: the glass's left end either way. What the first item draws begins at
 *  `../../../shared/layout/line.ts`'s `START` (`./PhoneBar.module.css`). */
const FORM = {
  foot: {
    room: BAR_HEIGHT.line,
    ground: "pr-(--safe-right) pb-(--safe-bottom) pl-(--safe-left) hairline-t",
    items: "h-control",
  },
  right: {
    room: BAR_LENGTHWISE,
    ground: "pt-[max(0.875rem,var(--safe-top))] pr-(--rail-pad) hairline-l",
    items: "h-full w-control mx-auto flex-col-reverse pb-[max(1.6875rem,calc(var(--safe-bottom)+0.375rem))]",
  },
  left: {
    room: BAR_LENGTHWISE,
    ground: "pb-[max(0.875rem,var(--safe-bottom))] pl-(--rail-pad) hairline-r",
    items: "h-full w-control mx-auto flex-col pt-[max(1.6875rem,calc(var(--safe-top)+0.375rem))]",
  },
} as const;

/** The phone's bar, `controls` at its end. */
export function PhoneStatusLine({ controls = [] }: { controls?: readonly StageControl[] }) {
  const notice = useNotice();
  const rail = useRail();
  const at = FORM[rail ?? "foot"];
  const phone = useApp((s) => s.phone);
  const dsp = useApp((s) => s.dsp);
  // the toasts' band along the meters (`../stage/toastBands.ts`), under the stage only (a rail has no room for words:
  // the stage takes the toasts)
  const row = useRef<HTMLElement>(null);
  const shape = usePhoneLine(useDiagMarked(row));
  const band = useRef<HTMLDivElement>(null);
  useToastBand("bottom", (rest) => (rail === null ? rowBand(band.current, row.current, rest) : null));
  return (
    <footer
      ref={row}
      className={cn(
        at.room,
        "relative shrink-0 text-note text-muted-foreground select-none",
        styles.bar,
        rail === null ? barSigns.row : [barSigns.rail, styles.rail],
      )}
      style={{ "--gap": `${String(shape.gap)}px` } as CSSProperties}
      data-status-line=""
      data-rail={rail ?? undefined}
    >
      <div className={cn("flex size-full flex-col bg-background", at.ground)}>
        <div className={cn("flex items-center", at.items)}>
          <div
            ref={band}
            className="relative flex min-h-0 min-w-0 items-center self-stretch overflow-hidden"
            data-toast-band=""
          >
            {/* the live status, always: what needs the person is a toast over it */}
            {phone ? (
              <StatusItems status={phone.status} dsp={dsp} shape={shape} failed={failed(phone.state)} place="line" />
            ) : null}
            {/* over it for a moment, moving nothing: that the page started this phone again (`../stage/BackNote.tsx`) */}
            {rail === null && notice?.text === CAME_BACK ? (
              <span
                className="absolute inset-x-0 inset-y-px flex items-center bg-background pl-[0.8125rem]"
                aria-hidden="true"
              >
                <span className="line-clamp-2 text-balance text-foreground" data-hint="back">
                  {CAME_BACK_SHORT}
                </span>
              </span>
            ) : null}
          </div>
          {/* a development build's diagnostics mark, a sign as the others: outside the toasts' band, before the controls */}
          <DiagSlot words={false} />
          <div
            role="group"
            aria-label="The phone's controls"
            className="flex shrink-0 items-center text-foreground"
            data-phone-controls="bar"
          >
            <LineContext value={shape}>
              {controls.map((c) =>
                phone ? <StageItem key={c.id} control={c} phone={phone} compact={false} place="bar" /> : null,
              )}
            </LineContext>
          </div>
          {/* the place of the bar's arrow, which stands over it: no item is ever in it */}
          <span aria-hidden="true" data-bar-end="" />
        </div>
      </div>
      <div className="sr-only" role="status" aria-live="polite">
        {notice?.text ?? ""}
      </div>
    </footer>
  );
}
