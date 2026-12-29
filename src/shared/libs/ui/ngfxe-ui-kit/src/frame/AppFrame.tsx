// SPDX-License-Identifier: MPL-2.0
// An app's frame: the page as a shell lays it out, in slots: a bar over the stage (`top`), what stands at the stage's
// start (`start`: a rail and its panel), the stage (`stage`), a bar along its side (`side`) or under it (`bottom`) with what stands at its end
// whatever it holds (`bottomEnd`: a toggle, or the stage's controls joining the bar), and what floats over the page
// (`overlays`: sheets, dialogs). It never scrolls (`overflow-clip`; its parts scroll themselves) and is the container
// for its parts' container queries (`@container/page`). It paints no background: the page's shows in the safe areas
// (a notch, a home indicator), which the middle keeps clear of at its end always, at its start where nothing stands,
// at top and foot while the bars stand over the stage, and at the foot beside a bar along its side.
//
// The bars stand in their own rows (`bars="in"`), or over the stage, which then has the whole window (`"over"`: an
// immersive view); there they slide off the window's edges while `away` (a transform, inert, the stage never moving)
// and back. Either way a bar has the whole of the edge it stands along. The frame knows nothing of what its slots hold;
// a shell fills them.

import type { ReactNode, Ref } from "react";

import { cn } from "../utils";

/** How a bar slides while the bars stand over the stage: the panels' motion. */
const SLIDE = "transition-transform duration-(--dur-panel) ease-(--ease-out)";

export interface AppFrameProps {
  top?: ReactNode;
  start?: ReactNode;
  stage: ReactNode;
  bottom?: ReactNode;
  bottomEnd?: ReactNode;
  /** A bar along one side of the stage in place of one under it: at the right edge of the page or at its left. */
  side?: { at: "left" | "right"; bar: ReactNode } | null;
  overlays?: ReactNode;
  /** The bars in their rows, or over the stage. */
  bars?: "in" | "over";
  /** The bars over the stage slid away (inert). */
  away?: boolean;
  /** The bars' holders (what a shell measures: how far a bar reaches into the stage while it is back). */
  topRef?: Ref<HTMLDivElement>;
  bottomRef?: Ref<HTMLDivElement>;
  [data: `data-${string}`]: string | undefined;
}

export function AppFrame({
  top,
  start,
  stage,
  bottom,
  bottomEnd,
  side = null,
  overlays,
  bars = "in",
  away = false,
  topRef,
  bottomRef,
  ...data
}: AppFrameProps) {
  const over = bars === "over";
  const gone = over && away;
  const hasTop = top !== undefined && top !== null;
  const beside =
    side === null ? null : (
      <div
        className={cn(
          "flex",
          over
            ? cn("absolute inset-y-0 z-(--z-chrome)", side.at === "left" ? "left-0" : "right-0", SLIDE)
            : // past the middle's room at the foot, to the page's end
              "-mb-(--safe-bottom) shrink-0",
          gone && (side.at === "left" ? "-translate-x-full" : "translate-x-full"),
        )}
        inert={gone}
        data-bars="side"
      >
        {side.bar}
      </div>
    );
  return (
    <div
      {...data}
      data-slot="app-frame"
      data-bars-at={bars}
      className={cn(
        "@container/page relative grid h-full grid-cols-[minmax(0,1fr)] overflow-clip",
        over
          ? "grid-rows-[minmax(0,1fr)]"
          : hasTop
            ? "grid-rows-[auto_minmax(0,1fr)_auto]"
            : "grid-rows-[minmax(0,1fr)_auto]",
      )}
    >
      <div
        ref={topRef}
        className={cn(
          over ? cn("absolute inset-x-0 top-0 z-(--z-chrome)", SLIDE) : "contents",
          gone && "-translate-y-full",
        )}
        inert={gone}
        data-bars="top"
      >
        {top}
      </div>
      <div
        className={cn(
          "flex min-h-0 min-w-0",
          // the safe area at a bar's side is the bar's
          (over || side?.at !== "right") && "pr-(--safe-right)",
          (start === undefined || start === null) && (over || side?.at !== "left") && "pl-(--safe-left)",
          over && "pt-(--safe-top)",
          (over || side !== null) && "pb-(--safe-bottom)",
        )}
        data-slot="app-frame-middle"
      >
        {start}
        {side?.at === "left" ? beside : null}
        {stage}
        {side?.at === "right" ? beside : null}
      </div>
      <div
        ref={bottomRef}
        className={cn(
          over ? cn("absolute inset-x-0 bottom-0 z-(--z-chrome)", SLIDE) : "contents",
          gone && "translate-y-full",
        )}
        inert={gone}
        data-bars="bottom"
      >
        {bottomEnd === undefined ? (
          bottom
        ) : (
          <div className="flex min-w-0 items-stretch" data-slot="app-frame-bottom">
            <div className="min-w-0 flex-1">{bottom}</div>
            {bottomEnd}
          </div>
        )}
      </div>
      {overlays}
    </div>
  );
}
