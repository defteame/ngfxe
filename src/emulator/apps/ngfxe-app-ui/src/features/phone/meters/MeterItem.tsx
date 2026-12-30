// SPDX-License-Identifier: MPL-2.0
// A status meter (the desktop's status bar, the phone's status line): the kit's `Meter`, an icon and words on a button
// that opens the menu section where it is set or shown in full, its whole state in a tooltip.

import { type ReactNode } from "react";

import { Meter } from "@ngfxe/ui-kit/components/meter";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { useAppStore } from "../../../store/context";
import type { LiveKind } from "../../../store/state";
import type { MenuSection } from "../../../store/store";
import { sectionOf } from "../registry/sections";

/** A value's tone: as text, muted, or as a warning (Paused, a slow phone). */
export const TONE = { text: "text-foreground", dim: "text-muted-foreground", warn: "text-warning" } as const;

const NONE: readonly LiveKind[] = [];

/** A status bar item: its icon and value on a button that opens `opens` (a menu section); `said` is its whole state,
 *  its accessible name and tooltip. `again`: the kinds whose words have folded into it (`../panels/useAsks.ts`), which
 *  a press says again. */
export function MeterItem({
  said,
  opens,
  again = NONE,
  children,
  ...data
}: {
  said: string;
  opens: MenuSection;
  again?: readonly LiveKind[];
  children: ReactNode;
  [data: `data-${string}`]: string;
}) {
  const store = useAppStore();
  return (
    <Tip side="top" tip={said} note={`Click: ${again.length === 0 ? sectionOf(opens).words : "what to do"}`}>
      <Meter
        aria-label={said}
        onClick={() => {
          if (again.length === 0) store.getState().setMenu(true, opens);
          for (const kind of again) store.getState().foldAsk(kind, false);
        }}
        {...data}
      >
        {children}
      </Meter>
    </Tip>
  );
}
