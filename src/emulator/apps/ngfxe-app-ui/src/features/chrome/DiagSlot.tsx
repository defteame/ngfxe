// SPDX-License-Identifier: MPL-2.0
// A bottom bar's place for a development build's "Diagnostics on" mark (`../../diag/mark.ts`): an empty item after the
// bar's words and before its controls, which the diagnostics collector (a separate script in development builds) fills,
// so the bar makes room for the mark rather than it covering the bar's words. Empty, it takes no room; every build has
// it, and the app's files are the same in both shapes. Short of room, the mark gives way (cut short, its whole words
// its title), never the bar's words. Filled, a rule stands before it (`./BarSep.tsx`), but in a card (`rule` false: a
// sideways phone's status, where the mark has a row of its own).

import { cn } from "@ngfxe/ui-kit/utils";

export function DiagSlot({ rule = true }: { rule?: boolean }) {
  return (
    <span
      className={cn(
        "flex min-w-0 items-center empty:hidden",
        rule && "before:mx-0.5 before:h-4 before:w-px before:flex-none before:bg-border",
      )}
      data-diag-slot=""
    />
  );
}
