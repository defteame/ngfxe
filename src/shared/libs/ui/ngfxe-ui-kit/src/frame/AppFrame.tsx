// SPDX-License-Identifier: MPL-2.0
// An app's frame: the page as a shell lays it out, in slots: a bar over the stage (`top`), what stands at the stage's
// start (`start`: a rail and its panel), the stage (`stage`), a bar under it (`bottom`) with what stands at its end
// whatever it holds (`bottomEnd`: a toggle, or the stage's controls joining the bar), and what floats over the page
// (`overlays`: sheets, dialogs). It never scrolls (`overflow-clip`; its parts scroll themselves) and is the container
// for its parts' container queries (`@container/page`). It paints no background: the page's shows in the safe areas
// (a notch, a home indicator), which the middle keeps clear of at its end always, at its start where nothing stands,
// and at top and foot while the bars stand over the stage.
//
// The bars stand in their own rows (`bars="in"`), or over the stage, which then has the whole window (`"over"`: an
// immersive view); there they slide off the window's edges while `away` (a transform, inert, the stage never moving)
// and back. The frame knows nothing of what its slots hold; a shell fills them.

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
          "flex min-h-0 min-w-0 pr-[env(safe-area-inset-right,0px)]",
          (start === undefined || start === null) && "pl-[env(safe-area-inset-left,0px)]",
          over && "pt-[env(safe-area-inset-top,0px)] pb-[env(safe-area-inset-bottom,0px)]",
        )}
        data-slot="app-frame-middle"
      >
        {start}
        {stage}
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
