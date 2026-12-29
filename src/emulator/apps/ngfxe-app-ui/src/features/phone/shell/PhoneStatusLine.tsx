// SPDX-License-Identifier: MPL-2.0
// The phone's bar on a phone's window (`docs/architecture/ui.md`, the shells): one finger-high line under the stage,
// over the home indicator's room. At its start the running phone's live status (`../meters/StatusItems.tsx`: the speed,
// the camera and microphone while in use and *Not saved*, the network and sound giving way to those on a narrow window,
// the machine time and cell name where there is room: `lineShape`; each opens its section), then after a rule the
// phone's controls (View, Menu) and the bar's toggle (`./BarToggle.tsx`). The status's place is the toasts' band: what
// needs the person (an error, an answer to their act, the sound not heard) is a toast over it
// (`../../../app/Toasts.tsx`), never over the keys or the bar's controls; other news is read out.
//
// Hidden (the toggle, kept), the bar gives its row to the stage but for the home indicator's safe area: its face slides
// out of the window (the kit's `Stow`, inert while away) and only the toggle's tab stays, floating over the stage's
// foot. On a sideways window the same meters stand packed, two to a row, over the controls aside, and fade with them.

import { useCallback, useRef, type ReactNode } from "react";

import { Stow } from "@ngfxe/ui-kit/components/motion";
import { cn } from "@ngfxe/ui-kit/utils";
import { BAR_HEIGHT } from "../../../shared/layout/barHeights";
import { useFloatProfile, useMeasureFloater } from "../../../shared/layout/occluders";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp } from "../../../store/context";
import { useNotice } from "./DesktopStatusBar";
import { nextMove } from "../../../model/skin/views";
import { failed, soundOut } from "../../../model/status/status";
import { StatusItems } from "../meters/StatusItems";
import { BarSep, DiagSlot } from "../../chrome";
import { BarToggle, useBarStowed } from "./BarToggle";
import { rowBand, useToastBand } from "../stage/toastBands";

/** The phone's bar, `controls` at its end; `side`: over the controls aside on a sideways window, the meters two to a
 *  row. */
export function PhoneStatusLine({ side = false, controls = null }: { side?: boolean; controls?: ReactNode }) {
  const notice = useNotice();
  const { line, lineSide, lineMore } = useShellLayout();
  const phone = useApp((s) => s.phone);
  const shape = side ? lineSide : phone && nextMove(phone) ? lineMore : line;
  const dsp = useApp((s) => s.dsp);
  const soundHeld = useApp((s) => s.soundHeld);
  const stowed = useBarStowed();
  // the toasts' band along the meters (`../stage/toastBands.ts`), upright only (sideways, the stage takes the toasts)
  const row = useRef<HTMLElement>(null);
  const band = useRef<HTMLDivElement>(null);
  // hidden, the row is the safe area's alone: the band stays where the bar stood, at the tab's place
  const tab = useRef<HTMLDivElement>(null);
  // the tab floats over the stage's foot: its part over the stage is measured, so "as large as fits" keeps keys clear
  // of it
  const overStage = useCallback(
    (e: HTMLElement) => ({ w: e.offsetWidth, h: e.offsetHeight - (row.current?.offsetHeight ?? 0) }),
    [],
  );
  useMeasureFloater(tab, useFloatProfile(), "tab", stowed && !side, overStage);
  useToastBand("bottom", (rest) => (side ? null : rowBand(band.current, stowed ? tab.current : row.current, rest)));
  // the live status, always: what needs the person is a toast over it
  const said = phone ? (
    <StatusItems
      status={phone.status}
      dsp={dsp}
      shape={shape}
      sound={soundOut(phone.status, phone.options.sound, soundHeld)}
      failed={failed(phone.state)}
      place="line"
      column={side}
    />
  ) : null;
  const live = (
    <div className="sr-only" role="status" aria-live="polite">
      {notice?.text ?? ""}
    </div>
  );
  if (side) {
    return (
      <Stow shown={!stowed} away="fade" edge="right">
        <div
          className="pointer-events-auto flex flex-col items-end rounded-lg bg-card/90 p-1 text-note text-muted-foreground shadow-[inset_0_0_0_1px_var(--edge),var(--shadow-menu)] backdrop-blur-sm select-none"
          data-status-line="side"
        >
          {said}
          <DiagSlot rule={false} />
          {live}
        </div>
      </Stow>
    );
  }
  // the bar's row: hidden, the safe area's alone (the stage takes the rest); face and tab stand at its foot at the
  // bar's height either way, the face sliding away, the tab staying. Hidden, the face's box takes no press (a press
  // there is the stage's)
  return (
    <footer
      ref={row}
      className={cn(
        stowed ? BAR_HEIGHT.lineStowed : BAR_HEIGHT.line,
        "relative shrink-0 bg-stage text-note text-muted-foreground select-none",
      )}
      data-status-line=""
      data-stowed={stowed ? "" : undefined}
    >
      <Stow
        shown={!stowed}
        className={cn(BAR_HEIGHT.line, "absolute inset-x-0 bottom-0", stowed && "pointer-events-none")}
      >
        <div className="flex size-full flex-col bg-background pr-[env(safe-area-inset-right,0px)] pb-[env(safe-area-inset-bottom,0px)] pl-[env(safe-area-inset-left,0px)] hairline-t">
          <div className="flex h-control items-center gap-0.5 pl-2.5">
            <div
              ref={band}
              className="flex min-w-0 flex-1 items-center self-stretch overflow-hidden"
              data-toast-band=""
            >
              {said}
            </div>
            {/* a development build's diagnostics mark: outside the toasts' band, before the controls */}
            <DiagSlot />
            {/* the bar's one rule: the status before it, the controls after */}
            {controls === null ? null : <BarSep />}
            {controls}
            {/* the toggle's place on the face, under its tab */}
            <span aria-hidden="true" className="w-target shrink-0" />
          </div>
        </div>
      </Stow>
      {/* the toggle's tab (the toggle itself): in the bar's look, its edge continuing the bar's line while the face is
          away */}
      <div
        ref={tab}
        className={cn(
          BAR_HEIGHT.line,
          "absolute right-0 bottom-0 flex w-[calc(var(--spacing-target)+env(safe-area-inset-right,0px))] bg-background pr-[env(safe-area-inset-right,0px)] text-foreground hairline-t",
          stowed && "rounded-tl-sm",
        )}
        data-bar-tab=""
      >
        <BarToggle shape="bar" />
        <span
          aria-hidden="true"
          className={cn(
            "pointer-events-none absolute inset-0 rounded-tl-sm [box-shadow:inset_1px_0_0_var(--border),inset_0_1px_0_var(--border)] transition-opacity duration-(--dur) ease-(--ease-out)",
            stowed ? "opacity-100" : "opacity-0",
          )}
        />
      </div>
      {live}
    </footer>
  );
}
