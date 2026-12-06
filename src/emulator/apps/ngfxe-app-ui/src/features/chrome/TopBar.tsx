// SPDX-License-Identifier: MPL-2.0
// The shell's top bar: 48 px (the wordmark, the screen's own controls, the palette's hint, Settings), plus the top and
// side safe areas where the page is laid out under the system's bars (a home-screen app's status bar, a landscape
// notch), its controls clear of them. Its height and the status bar's (`./StatusBar.tsx`) are what *Fit* subtracts,
// from the one source both draw by (`../../shared/layout/barHeights.ts`). Its controls' focus rings stand inside them
// (`globals.css`), since one outside would touch the window's top. A menu opened from it starts 4 px below its edge in
// any density (`belowBar`).

import type { ReactNode, Ref } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { BAR_HEIGHT } from "../../shared/layout/barHeights";

export function TopBar({
  children,
  className,
  ref,
  giveWay,
  toastOver = false,
}: {
  children: ReactNode;
  className?: string;
  ref?: Ref<HTMLElement>;
  /** How many of its parts gave way (`./giveWay.ts`), where the bar's owner measures it. */
  giveWay?: number;
  /** A toast stands in its band (`data-toast-over`): its own words make way. */
  toastOver?: boolean;
}) {
  return (
    <header
      ref={ref}
      data-top-bar=""
      data-give-way={giveWay}
      data-toast-over={toastOver ? "" : undefined}
      className={cn(
        BAR_HEIGHT.top,
        "flex shrink-0 items-center gap-2 bg-background pt-[env(safe-area-inset-top,0px)] pr-[max(0.75rem,env(safe-area-inset-right,0px))] pb-0.5 pl-[max(0.75rem,calc(env(safe-area-inset-left,0px)+0.25rem))] hairline-b select-none",
        className,
      )}
    >
      {children}
    </header>
  );
}
