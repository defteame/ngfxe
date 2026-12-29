// SPDX-License-Identifier: MPL-2.0
// An app's frame: the page as a shell lays it out, in slots: a bar over the stage (`top`), what stands at the stage's
// start (`start`: a rail and its panel), the stage (`stage`), a bar along its side (`side`) or under it (`bottom`) with what stands at its end
// whatever it holds (`bottomEnd`: a toggle, or the stage's controls joining the bar), and what floats over the page
// (`overlays`: sheets, dialogs). It never scrolls (`overflow-clip`; its parts scroll themselves) and is the container
// for its parts' container queries (`@container/page`). It paints no background: the page's shows in the safe areas
// (a notch, a home indicator), which the middle keeps clear of at its end always, at its start and its top where nothing
// stands, at top and foot while the bars are away, and at the foot beside a bar along its side.
//
// The bars stand in their own rows, each along the whole of its edge, and cover nothing. `away`, the stage has the whole
// window at once and they slide off its edges (a transform, inert); back, the stage gives the rows at once and they
// slide in. The frame knows nothing of what its slots hold; a shell fills them. One thing stands over both the bars and
// the stage and moves with neither: the control that hides the bars and brings them back (`corner`), the same element
// whichever they are.

import type { ReactNode } from "react";

import { cn } from "../utils";

/** How a bar comes and goes: the motion of a size (`../components/motion.tsx`'s `flip`), so that what stands on the stage
 *  and takes its new room with it moves as one with the bar. */
const SLIDE = "transition-transform duration-(--dur-size) ease-(--ease-out)";

/** One that is away has no row, and leaves over the stage. */
const AWAY = "absolute z-(--z-chrome)";

export interface AppFrameProps {
  top?: ReactNode;
  start?: ReactNode;
  stage: ReactNode;
  bottom?: ReactNode;
  bottomEnd?: ReactNode;
  /** A bar along one side of the stage in place of one under it: at the right edge of the page or at its left. */
  side?: { at: "left" | "right"; bar: ReactNode } | null;
  /** What hides the bars and brings them back, placed by itself in the whole of the frame. */
  corner?: ReactNode;
  overlays?: ReactNode;
  /** The bars slid away (inert), the stage on the whole window. */
  away?: boolean;
  [data: `data-${string}`]: string | undefined;
}

export function AppFrame({
  top,
  start,
  stage,
  bottom,
  bottomEnd,
  side = null,
  corner,
  overlays,
  away = false,
  ...data
}: AppFrameProps) {
  const hasTop = top !== undefined && top !== null;
  const beside =
    side === null ? null : (
      <div
        className={cn(
          "flex",
          SLIDE,
          away
            ? cn(AWAY, "inset-y-0", side.at === "left" ? "left-0 -translate-x-full" : "right-0 translate-x-full")
            : // past the middle's room at the foot, to the page's end
              "-mb-(--safe-bottom) shrink-0",
        )}
        inert={away}
        data-bars="side"
      >
        {side.bar}
      </div>
    );
  return (
    <div
      {...data}
      data-slot="app-frame"
      data-bars-away={away ? "" : undefined}
      className={cn(
        "@container/page relative grid h-full grid-cols-[minmax(0,1fr)] overflow-clip",
        away
          ? "grid-rows-[minmax(0,1fr)]"
          : hasTop
            ? "grid-rows-[auto_minmax(0,1fr)_auto]"
            : "grid-rows-[minmax(0,1fr)_auto]",
      )}
    >
      {hasTop ? (
        <div className={cn(SLIDE, away && [AWAY, "inset-x-0 top-0 -translate-y-full"])} inert={away} data-bars="top">
          {top}
        </div>
      ) : null}
      <div
        className={cn(
          "flex min-h-0 min-w-0",
          // the safe area at a bar's side is the bar's
          (away || side?.at !== "right") && "pr-(--safe-right)",
          (start === undefined || start === null) && (away || side?.at !== "left") && "pl-(--safe-left)",
          (away || !hasTop) && "pt-(--safe-top)",
          (away || side !== null) && "pb-(--safe-bottom)",
        )}
        data-slot="app-frame-middle"
      >
        {start}
        {side?.at === "left" ? beside : null}
        {stage}
        {side?.at === "right" ? beside : null}
      </div>
      <div className={cn(SLIDE, away && [AWAY, "inset-x-0 bottom-0 translate-y-full"])} inert={away} data-bars="bottom">
        {bottomEnd === undefined ? (
          bottom
        ) : (
          <div className="flex min-w-0 items-stretch" data-slot="app-frame-bottom">
            <div className="min-w-0 flex-1">{bottom}</div>
            {bottomEnd}
          </div>
        )}
      </div>
      {corner}
      {overlays}
    </div>
  );
}
