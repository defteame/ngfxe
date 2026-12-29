// SPDX-License-Identifier: MPL-2.0
// The corner of a phone's window where the bar's toggle is (`./BarTab.module.css`): at the end of the bar while it shows,
// the tab of a hidden one in the same place, whether the person hid it (`./PhoneStatusLine.tsx`) or the full screen did
// (`../stage/BarsHandle.tsx`).

import type { ReactNode, Ref } from "react";

import { useTabWide } from "../../../shared/layout/occluders";
import { useRail } from "../../../shared/layout/rail";
import styles from "./BarTab.module.css";

/** `away`: the bar is hidden, and the tab reaches over the stage, whichever of the two the page has first; `over`: it
 *  stands over the stage, no row of the bar's under it. `children`: its one button. */
export function BarTab({
  away,
  over = false,
  ref,
  children,
}: {
  away: boolean;
  over?: boolean;
  ref: Ref<HTMLDivElement>;
  children: ReactNode;
}) {
  const wide = useTabWide();
  return (
    <div
      ref={ref}
      className={`${styles.tab ?? ""} ${away ? "z-(--z-chrome)" : ""}`}
      data-bar-tab=""
      data-at={useRail() ?? "foot"}
      data-away={away ? "" : undefined}
      data-over={over ? "" : undefined}
      data-wide={away && wide ? "" : undefined}
    >
      {children}
    </div>
  );
}
