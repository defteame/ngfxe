// SPDX-License-Identifier: MPL-2.0
// Signal bars, 0..4 lit: the network's meter's and the menu's Status section's.

import { cn } from "@ngfxe/ui-kit/utils";

/** Signal bars, 0..4 lit. */
export function Bars({ n, className }: { n: number; className?: string }) {
  return (
    <span className={cn("inline-flex h-3.5 items-end gap-[2px]", className)} aria-label={`${n} of 4 bars`} role="img">
      {[1, 2, 3, 4].map((i) => (
        <span
          key={i}
          className={cn("w-[3px] rounded-[1px]", i <= n ? "bg-current" : "bg-muted-foreground/30")}
          style={{ height: `${3 + i * 2.5}px` }}
        />
      ))}
    </span>
  );
}
