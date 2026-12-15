// SPDX-License-Identifier: MPL-2.0
// A model's tile in a line: its picture and its name, a link to its family's page.

import type { ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

import { href } from "../../model/routes.ts";
import type { ProductRow } from "../../model/wire.ts";
import { Link } from "../../shared/ui/Link.tsx";
import { LINK_CARD } from "../../shared/ui/links.ts";
import { Photo } from "../parts/index.ts";

export function ModelTile({ row, current }: { row: ProductRow; current: boolean }): ReactNode {
  return (
    <Link
      to={href.family(row.id)}
      data-model={row.id}
      data-current={current}
      aria-current={current ? "page" : undefined}
      className={cn(
        LINK_CARD,
        "flex w-24 flex-col items-center gap-1 p-1.5 text-center text-note aria-[current=page]:border-selected-border aria-[current=page]:bg-selected-card",
      )}
    >
      <Photo row={row} className="h-row-page w-full" />
      <span className="line-clamp-2" title={row.model}>
        {row.model}
      </span>
    </Link>
  );
}
