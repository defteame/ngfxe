// SPDX-License-Identifier: MPL-2.0
// A headline figure on a card, the whole card a link to what it counts.

import type { ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

import { Link } from "./Link.tsx";
import { LINK_CARD } from "./links.ts";

export function StatFigure({
  label,
  value,
  href,
  note,
}: {
  label: string;
  value: number;
  href: string;
  note?: string;
}): ReactNode {
  return (
    <Link to={href} data-stat={label} className={cn(LINK_CARD, "flex min-w-0 flex-col gap-0.5 px-4 py-3")}>
      <span className="text-note text-muted-foreground">{label}</span>
      <span className="font-heading text-page-title font-semibold tracking-tight tabular-nums">
        {value.toLocaleString("en")}
      </span>
      {note !== undefined ? <span className="text-note text-muted-foreground">{note}</span> : null}
    </Link>
  );
}
