// SPDX-License-Identifier: MPL-2.0
// A count beside a name.

import type { ComponentProps } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { cn } from "@ngfxe/ui-kit/utils";

/** A badge's tone: one of the kit Badge's variants. */
export type BadgeVariant = NonNullable<ComponentProps<typeof Badge>["variant"]>;

/** A count beside a name (a page's items, a group's rows, a facet's ticks). */
export function Count({ n, tone = "secondary", className }: { n: number; tone?: BadgeVariant; className?: string }) {
  return (
    <Badge variant={tone} className={cn("tabular-nums", className)}>
      {n.toLocaleString("en")}
    </Badge>
  );
}
