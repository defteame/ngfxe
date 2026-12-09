// SPDX-License-Identifier: MPL-2.0
// A row of contacts, conversations or calls: who, a line under it, and what stands at its end; one that opens something
// is a button as wide as the row.

import type { ReactNode } from "react";

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { LIST_ROW_LINE } from "@ngfxe/ui-kit/components/list";
import { cn } from "@ngfxe/ui-kit/utils";

const ROW = "flex w-full min-w-0 items-center gap-3 px-row-x py-2 text-left";

export function PersonRow({
  lead,
  name,
  note,
  end,
  cut = false,
  strong = false,
  onOpen,
  ...data
}: {
  lead: ReactNode;
  name: string;
  /** The line under the name. */
  note?: string | undefined;
  /** It is words to be read elsewhere: cut where it is long (a number never is). */
  cut?: boolean;
  end?: ReactNode;
  /** Something in it has not been looked at yet. */
  strong?: boolean;
  onOpen?: () => void;
  [data: `data-${string}`]: string | number | undefined;
}) {
  const body = (
    <>
      {lead}
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="text-body font-strong wrap-anywhere text-foreground" dir="auto">
          {name}
        </span>
        {note === undefined || note === "" ? null : (
          <span
            className={cn(
              "text-note tabular-nums",
              cut ? "truncate" : "wrap-anywhere",
              strong ? "text-foreground" : "text-muted-foreground",
            )}
            dir="auto"
          >
            {note}
          </span>
        )}
      </span>
      {end === undefined ? null : (
        <span className="flex shrink-0 items-center gap-2 text-note text-muted-foreground tabular-nums">{end}</span>
      )}
    </>
  );
  return (
    <li className={cn("scroll-mb-32", LIST_ROW_LINE)} {...data}>
      {onOpen === undefined ? (
        <div className={ROW}>{body}</div>
      ) : (
        <button
          type="button"
          className={cn(
            ROW,
            interactive({ focus: "inside", fill: "quiet", icon: "none" }),
            "scroll-mb-32 transition-colors duration-(--dur-fast)",
          )}
          onClick={onOpen}
        >
          {body}
        </button>
      )}
    </li>
  );
}
