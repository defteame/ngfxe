// SPDX-License-Identifier: MPL-2.0
// A row of the phone's calendar, to-do list or notes: its icon, its words, and what is known of it in a quiet line.

import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { LIST_ROW_LINE } from "@ngfxe/ui-kit/components/list";
import { cn } from "@ngfxe/ui-kit/utils";

export function EntryRow({
  icon: Icon,
  text,
  facts = [],
  end,
  quiet = false,
}: {
  icon: LucideIcon;
  text: string;
  facts?: readonly (string | null)[];
  end?: ReactNode;
  quiet?: boolean;
}) {
  const said = facts.filter((x) => x !== null && x !== "");
  return (
    <li className={cn("flex min-w-0 items-start gap-3 px-row-x py-2.5", LIST_ROW_LINE)}>
      <span className="flex h-(--text-body--line-height) shrink-0 items-center text-muted-foreground">
        <Icon aria-hidden="true" className="size-icon-sm" />
      </span>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span
          className={cn("text-body wrap-anywhere whitespace-pre-wrap select-text", quiet && "text-muted-foreground")}
          dir="auto"
        >
          {text === "" ? "No text" : text}
        </span>
        {said.length === 0 ? null : (
          <span className="text-note wrap-anywhere text-muted-foreground tabular-nums">{said.join(" · ")}</span>
        )}
      </span>
      {end}
    </li>
  );
}
