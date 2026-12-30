// SPDX-License-Identifier: MPL-2.0
// The shell's status bar: 32 px, or the small control's height where taller (40 px in the comfortable density; one
// source, `../../shared/layout/barHeights.ts`), plus the bottom and side safe areas where the page is laid out under
// the system's bars. What stands at its end (the frame's `bottomEnd`, a stage's controls) shares its ground
// (`./StatusBarEnd.tsx`).

import type { ReactNode, Ref } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { BAR_HEIGHT } from "../../shared/layout/barHeights";
import signs from "./BarSigns.module.css";
import styles from "./StatusBar.module.css";

/** The bar's ground, its own and its end's: height, edge, the page's ground, the home indicator's room, and the one gap
 *  between its items. */
export const BAR_GROUND = cn(
  styles.bar,
  signs.row,
  BAR_HEIGHT.status,
  "flex shrink-0 items-center bg-background pt-0.5 pb-(--safe-bottom) text-note text-muted-foreground hairline-t select-none",
);

/** The status bar; `joined`: something stands at its end (`StatusBarEnd`), which keeps the window's edge. Its first
 *  words start where the top bar's wordmark does. `over`: it stands over its page's foot, in the room the page keeps
 *  there (`STATUS_ROOM`), and takes none of the page's own, so nothing moves as it comes and goes. `away`: it has
 *  nothing to say, so it is out of sight and takes no room, its words still read by assistive technology (a live region
 *  that is there before its words come says them). */
export function StatusBar({
  children,
  className,
  ref,
  joined = false,
  over = false,
  away = false,
}: {
  children: ReactNode;
  className?: string;
  ref?: Ref<HTMLElement>;
  joined?: boolean;
  over?: boolean;
  away?: boolean;
}) {
  return (
    <footer
      ref={ref}
      className={cn(
        away
          ? "sr-only"
          : [
              BAR_GROUND,
              over && "absolute inset-x-0 bottom-0 z-(--z-chrome)",
              "pl-[max(0.75rem,calc(var(--safe-left)+0.25rem))]",
              joined ? "" : "pr-[max(0.125rem,var(--safe-right))]",
            ],
        className,
      )}
      data-status-bar-away={away ? "" : undefined}
      data-status-bar=""
    >
      {children}
    </footer>
  );
}
