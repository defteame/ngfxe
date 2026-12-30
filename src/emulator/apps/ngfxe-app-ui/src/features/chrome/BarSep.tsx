// SPDX-License-Identifier: MPL-2.0
// A quiet rule between a bar's groups: a line that takes no room at all, not even its own (`./StatusBar.module.css`).
// Every item of a bar has the same room on either side, so the rule stands in the middle of a gap that is as wide as any
// other.
import { cn } from "@ngfxe/ui-kit/utils";
import styles from "./StatusBar.module.css";

export function BarSep() {
  return <span className={cn(styles.rule, "h-4 shrink-0 bg-border")} aria-hidden="true" data-sep="" />;
}
