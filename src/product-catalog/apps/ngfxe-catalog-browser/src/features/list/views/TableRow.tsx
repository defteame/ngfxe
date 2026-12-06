// SPDX-License-Identifier: MPL-2.0
// A table's line: a group's heading, or a row with its cells on one line, or stacked (a phone's window) as the kit's
// list rows are: its title, then the other columns' values on a muted line under it, joined by dots, two lines at most.
// A row's lead holds, as the list needs them, a folded model's toggle, the comparison's check (while selecting) and the
// picture (where chosen).

import { ChevronRightIcon } from "lucide-react";
import { type ReactNode, memo } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Checkbox } from "@ngfxe/ui-kit/components/checkbox";
import { cn } from "@ngfxe/ui-kit/utils";

import type { FieldDef } from "../../../model/fields.ts";
import type { Line } from "../../../model/lines.ts";
import { valueText } from "../../../model/list.ts";
import { thumbWidth } from "../../../model/thumbs.ts";
import { type CellColumn, cellOf, nameOf, type Row } from "../../../model/wire.ts";
import { Link } from "../../../shared/ui/Link.tsx";
import { CELL_LINK } from "../../../shared/ui/links.ts";
import { FieldCell, Photo } from "../../parts/index.ts";
import { BARE } from "./CardDetails.tsx";

/** A cell's separator, drawn inside it so a row is exactly its height. */
const CELL = "shadow-[inset_0_-1px_0_var(--border)]";

/** A stacked row's parts: the columns of its title, and those of its facts. */
export interface Stack {
  title: readonly FieldDef[];
  facts: readonly FieldDef[];
}

/** A stacked row's fact of a column, as a card words it: its value, with its unit or led by its column's name; a yes
 *  its column's name; a no or no value nothing. */
function factOf(def: FieldDef, row: Row, cells: ReadonlyMap<string, CellColumn>, unread: ReadonlySet<string>) {
  if (def.lazy === true) {
    const statements = cells.get(def.id)?.[row.id] ?? [];
    if ((cells.has(def.id) && statements.length === 0) || (!cells.has(def.id) && unread.has(def.id))) return null;
    return <FieldCell def={def} row={row} statements={statements} column={cells.has(def.id) ? "ready" : "loading"} />;
  }
  const value = cellOf(row, def.id);
  if (typeof value === "boolean") return value ? def.title : null;
  if (valueText(def, value) === "") return null;
  const cell = <FieldCell def={def} row={row} />;
  if (def.unit !== undefined)
    return (
      <>
        {cell}&nbsp;{def.unit}
      </>
    );
  return BARE.has(def.id) ? (
    cell
  ) : (
    <>
      {def.title}:&nbsp;{cell}
    </>
  );
}

/** The row's lead: what it holds, and the picture's height. */
export interface Lead {
  fold: boolean;
  tick: boolean;
  picture: number | null;
}

export const TableRow = memo(function TableRow({
  line,
  id,
  rowIndex,
  height,
  columns,
  lead,
  stack = null,
  span,
  title,
  href,
  linkFields,
  cells,
  unread,
  marked,
  selected,
  ticked,
  onToggle,
  onTick,
}: {
  line: Line;
  id: string;
  /** Its `aria-rowindex`. */
  rowIndex: number;
  height: number;
  columns: readonly FieldDef[];
  lead: Lead;
  /** Stacked (a phone's window): the title's and the facts' columns. */
  stack?: Stack | null;
  /** The columns a group's heading spans. */
  span: number;
  /** A group's field title. */
  title: string;
  href: string;
  linkFields: readonly string[];
  cells: ReadonlyMap<string, CellColumn>;
  unread: ReadonlySet<string>;
  /** The keyboard's row. */
  marked: boolean;
  selected: boolean;
  ticked: boolean;
  /** Folds or unfolds a group (by path) or a model (by id). */
  onToggle: (key: string, model: boolean) => void;
  onTick: (id: string) => void;
}): ReactNode {
  if (line.kind === "group") {
    return (
      <tr id={id} aria-rowindex={rowIndex} data-group={line.group.path} style={{ height }}>
        <td colSpan={span} className={cn("p-0", CELL, marked ? "bg-hover" : "bg-muted/50")}>
          <button
            type="button"
            tabIndex={-1}
            aria-expanded={line.open}
            onClick={() => onToggle(line.group.path, false)}
            style={{ paddingInlineStart: `calc(var(--spacing-row-x) + ${line.depth} * var(--spacing-indent))` }}
            className="sticky left-0 flex h-full min-h-target max-w-full items-center gap-1.5 pr-3 text-left text-body font-strong outline-none"
          >
            <ChevronRightIcon
              aria-hidden="true"
              className={cn(
                "size-icon-xs shrink-0 text-muted-foreground transition-transform",
                line.open && "rotate-90",
              )}
            />
            {/* one line, as narrow as a phone's window: the field's name gives way before its value */}
            <span className="min-w-0 shrink-4 truncate font-normal text-muted-foreground" title={title}>
              {title}
            </span>
            <span className="min-w-0 truncate" title={line.group.label}>
              {line.group.label}
            </span>
            <Badge variant="secondary" className="shrink-0 tabular-nums">
              {line.group.count}
            </Badge>
          </button>
        </td>
      </tr>
    );
  }
  const row = line.rows[0];
  if (row === undefined) return null;
  const leading = lead.fold || lead.tick || lead.picture !== null;
  return (
    <tr
      id={id}
      aria-rowindex={rowIndex}
      aria-selected={selected}
      data-row={row.id}
      data-row-id={row.id}
      {...(line.model !== undefined
        ? { "data-model": String(line.model.types), "data-unfolded": line.model.open }
        : {})}
      {...(line.member === true ? { "data-member": "" } : {})}
      data-active={marked}
      data-selected={selected}
      {...(lead.tick ? { "data-ticked": ticked } : {})}
      style={{ height }}
      className="group/row cursor-default bg-background hover:overlay-hover data-[active=true]:overlay-hover data-[selected=true]:bg-selected data-[ticked=true]:bg-selected"
    >
      {leading ? (
        <td className={cn("sticky left-0 bg-inherit py-0 pl-3", CELL)}>
          <span className="flex items-center gap-2">
            {lead.fold ? (
              line.model !== undefined ? (
                <button
                  type="button"
                  tabIndex={-1}
                  aria-expanded={line.model.open}
                  aria-label={`${line.model.open ? "Fold" : "Unfold"} the ${line.model.types} product types of ${nameOf(row)}`}
                  onClick={() => onToggle(row.id, true)}
                  className="relative flex shrink-0 items-center gap-0.5 rounded-sm text-note text-muted-foreground tabular-nums outline-none after:absolute after:-inset-(--spacing-hit-text) hover:text-foreground"
                >
                  <ChevronRightIcon
                    aria-hidden="true"
                    className={cn("size-icon-xs transition-transform", line.model.open && "rotate-90")}
                  />
                  {line.model.types}
                </button>
              ) : (
                <span aria-hidden="true" className="w-6 shrink-0" />
              )
            ) : null}
            {lead.tick ? (
              <Checkbox
                aria-label={`Compare ${row.id}`}
                tabIndex={-1}
                checked={ticked}
                onCheckedChange={() => onTick(row.id)}
              />
            ) : null}
            {lead.picture !== null ? (
              <Link to={href} tabIndex={-1} aria-label={`Open ${row.id}`}>
                <Photo row={row} eager style={{ height: lead.picture, width: thumbWidth(lead.picture) }} />
              </Link>
            ) : null}
          </span>
        </td>
      ) : null}
      {stack !== null ? (
        <td className={cn("max-w-0 px-3 py-2", CELL, line.member === true && !leading && "pl-8")}>
          <span className="flex min-w-0 flex-col gap-0.5">
            <Link to={href} tabIndex={-1} className={cn(CELL_LINK, "truncate font-strong")} data-stacked-title="">
              {stack.title.map((def, i) => (
                <span key={def.id}>
                  {i > 0 ? <span aria-hidden="true">{"\u00a0· "}</span> : null}
                  <span className={def.mono === true ? "font-mono" : undefined}>
                    <FieldCell def={def} row={row} />
                  </span>
                </span>
              ))}
            </Link>
            <span className="line-clamp-2 text-note text-muted-foreground" data-stacked-facts="">
              {stack.facts
                .map((def) => ({ def, fact: factOf(def, row, cells, unread) }))
                .filter((f) => f.fact !== null)
                .map((f, i) => (
                  <span key={f.def.id}>
                    {i > 0 ? <span aria-hidden="true">{"\u00a0· "}</span> : null}
                    <span className="inline-flex max-w-full align-bottom">{f.fact}</span>
                  </span>
                ))}
            </span>
          </span>
        </td>
      ) : null}
      {(stack === null ? columns : []).map((def, i) => (
        <td
          key={def.id}
          className={cn(
            "max-w-0 truncate px-3 py-0",
            CELL,
            def.type === "number" && "text-right tabular-nums",
            def.mono === true && "font-mono",
            i === 0 && line.member === true && !leading && "pl-8",
          )}
        >
          {def.lazy === true ? (
            <FieldCell
              def={def}
              row={row}
              statements={cells.get(def.id)?.[row.id] ?? []}
              column={cells.has(def.id) ? "ready" : unread.has(def.id) ? "failed" : "loading"}
            />
          ) : linkFields.includes(def.id) ? (
            <Link to={href} tabIndex={-1} className={cn(CELL_LINK, "font-strong")}>
              <FieldCell def={def} row={row} />
            </Link>
          ) : (
            <FieldCell def={def} row={row} />
          )}
        </td>
      ))}
    </tr>
  );
});
