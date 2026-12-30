// SPDX-License-Identifier: MPL-2.0
// What stands at the status bar's end (the frame's `bottomEnd`, a stage's controls), on the bar's ground
// (`./StatusBar.tsx`) after the bar's rule (`./BarSep.tsx`): it holds the window's edge and safe area, its last icon as
// far from that edge as the bar's first words are from the other.

import type { ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { BarSep } from "./BarSep";
import { BAR_GROUND } from "./StatusBar";
import styles from "./StatusBar.module.css";

export function StatusBarEnd({ children }: { children: ReactNode }) {
  return (
    <div
      className={cn(BAR_GROUND, styles.end, "pr-[max(calc(var(--spacing)*0.5),var(--safe-right))] text-foreground")}
      data-status-bar-end=""
    >
      <BarSep />
      {children}
    </div>
  );
}
