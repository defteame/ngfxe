// SPDX-License-Identifier: MPL-2.0
// A compared product type's column head: its picture, its name, and a menu that moves it earlier or later or removes
// it from the comparison. Under a mouse the head is also dragged to another place.

import { EllipsisIcon } from "lucide-react";
import type { PointerEvent, ReactNode } from "react";

import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { RowIconButton } from "@ngfxe/ui-kit/components/list";

import { href } from "../../model/routes.ts";
import type { ProductRow } from "../../model/wire.ts";
import type { Resource } from "../../store/hooks.ts";
import { Failed } from "../../shared/ui/Failed.tsx";
import { Link } from "../../shared/ui/Link.tsx";
import { QUIET_LINK } from "../../shared/ui/links.ts";
import { Photo } from "../parts/index.ts";

export function ColumnHead({
  id,
  row,
  at,
  n,
  dragging,
  failure,
  onPress,
  onStep,
  onRemove,
}: {
  id: string;
  /** Undefined for a designator no product type has. */
  row: ProductRow | undefined;
  /** Its place, from 0, of `n`. */
  at: number;
  n: number;
  /** Shown where a drag would drop it. */
  dragging: boolean;
  /** Its read, or a read it depends on, that failed. */
  failure: { read: Resource<unknown>; failed: string } | null;
  /** A press on the head: a drag may start. */
  onPress: (e: PointerEvent<HTMLTableCellElement>) => void;
  onStep: (by: -1 | 1) => void;
  onRemove: () => void;
}): ReactNode {
  return (
    <th
      scope="col"
      data-compare={id}
      data-dragging={dragging}
      onPointerDown={onPress}
      // dragging a link or a picture moves the column, not the link
      onDragStart={(e) => e.preventDefault()}
      className="sticky top-0 z-(--z-raised) border-b bg-background px-3 py-2 text-left align-top font-normal select-none data-[dragging=true]:bg-hover"
    >
      <div className="flex min-w-0 items-start gap-3">
        {row === undefined ? (
          <span className="min-w-0 flex-1 text-destructive">{id}: no such product type</span>
        ) : (
          // on a narrow page the picture stands over the name, which keeps the column's width
          <div className="flex min-w-0 flex-1 flex-col gap-2 @3xl/page:flex-row @3xl/page:gap-3">
            <Link to={href.product(id)} tabIndex={-1} aria-hidden="true" className="shrink-0 self-start">
              <Photo row={row} className="h-row-page w-14" />
            </Link>
            <div className="flex min-w-0 flex-1 flex-col gap-0.5">
              <Link to={href.product(id)} className={QUIET_LINK}>
                <span className="block font-strong break-words">Nokia {row.model}</span>
              </Link>
              <span className="font-mono text-note text-muted-foreground" data-designator={id}>
                {id}
              </span>
            </div>
          </div>
        )}
        <Menu>
          <MenuTrigger>
            <RowIconButton label={`Actions for ${id}`} data-handle={id}>
              <EllipsisIcon aria-hidden="true" />
            </RowIconButton>
          </MenuTrigger>
          <MenuContent title={id} align="end">
            <MenuItem disabled={at === 0} onSelect={() => onStep(-1)}>
              Move earlier
            </MenuItem>
            <MenuItem disabled={at === n - 1} onSelect={() => onStep(1)}>
              Move later
            </MenuItem>
            <MenuItem onSelect={onRemove}>Remove from comparison</MenuItem>
          </MenuContent>
        </Menu>
      </div>
      {failure !== null ? (
        <div className="mt-2">
          <Failed error={failure.read.error} onRetry={failure.read.retry}>
            {failure.failed}
          </Failed>
        </div>
      ) : null}
    </th>
  );
}
