// SPDX-License-Identifier: MPL-2.0
// A list as a table: columns sorted by their headings (a press cycles ascending, descending, off; Shift adds a key) and
// resized by their splitters, groups and models that fold, and only the rows in view drawn, each a row's height from
// the density's token. The arrow and page keys move the marked row, Enter opens it (ticks it, while selecting) and
// Space ticks it for the comparison. Narrower than 30rem (a phone's window) each row stacks as the kit's list rows do:
// its linked fields its title, the other columns' values a muted line under it, the sort the toolbar's.

import { ArrowDownIcon, ArrowUpIcon } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useCallback, useId, useMemo, useRef, useState } from "react";

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Splitter } from "@ngfxe/ui-kit/components/splitter";
import { cn } from "@ngfxe/ui-kit/utils";

import type { FieldDef } from "../../../model/fields.ts";
import { linesOf, rowsOfLines } from "../../../model/lines.ts";
import type { Group, SortKey } from "../../../model/list.ts";
import { thumbWidth } from "../../../model/thumbs.ts";
import type { CellColumn, Row } from "../../../model/wire.ts";
import { plainDoc } from "../../../model/words.ts";
import type { CompareSet } from "../../../store/prefs.ts";
import { forBrowser, navigate } from "../../../shared/lib/router.ts";
import { useElementWidth, useTokenPx, useVirtual } from "../../../shared/lib/virtual.ts";
import { useOpenInPanel } from "../../parts/index.ts";
import { type Lead, TableRow } from "./TableRow.tsx";

const MIN_WIDTH = 56;
/** Narrower than this (30rem at the root's 16 px), the rows stack. */
const STACK_BELOW = 480;
const MAX_WIDTH = 800;
const USUAL_WIDTH = 140;

const toggled = (set: ReadonlySet<string>, key: string) => {
  const next = new Set(set);
  if (!next.delete(key)) next.add(key);
  return next;
};

export function Table(props: {
  rows: readonly Row[];
  groups: readonly Group[] | null;
  groupTitle: (group: Group) => string;
  columns: readonly FieldDef[];
  cells: ReadonlyMap<string, CellColumn>;
  unread: ReadonlySet<string>;
  sort: readonly SortKey[];
  onSort: (field: string, add: boolean) => void;
  widths: Readonly<Record<string, number>>;
  onResize: (field: string, width: number) => void;
  rowHref: (row: Row) => string;
  /** The columns whose cells link to the row. */
  linkFields: readonly string[];
  /** The rows' pictures' height; null for none. */
  picture: number | null;
  compare: CompareSet | null;
  selecting: boolean;
  label: string;
  /** The row open in the side panel. */
  selected: string | null;
  /** A folded model's other product types. */
  members: ((row: Row) => readonly Row[]) | undefined;
}): ReactNode {
  const { rows, groups, columns, sort, widths, compare, members } = props;
  const prefix = useId();
  const scroller = useRef<HTMLDivElement>(null);
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(new Set());
  const [active, setActive] = useState(-1);
  const selecting = props.selecting && compare !== null;
  const lines = useMemo(
    () => linesOf(rows, groups, folded, { unfolded, members }),
    [rows, groups, folded, unfolded, members],
  );
  const control = useTokenPx("--spacing-control");
  const bodyLine = useTokenPx("--text-body--line-height");
  const noteLine = useTokenPx("--text-note--line-height");
  const shown = useElementWidth(scroller);
  const stacked = shown > 0 && shown < STACK_BELOW;
  // a stacked row: its title's line, then two of its facts', 8 px above and below
  const line = stacked ? Math.max(control, bodyLine + 2 + 2 * noteLine + 16) : control;
  const rowHeight = props.picture === null ? line : Math.max(line, props.picture + 8);
  const size = useCallback(
    (i: number) => (lines[i]?.kind === "group" ? control : rowHeight),
    [lines, control, rowHeight],
  );
  const virtual = useVirtual({ scroller, count: lines.length, size, header: stacked ? 0 : control });
  const lead: Lead = useMemo(
    () => ({ fold: members !== undefined, tick: selecting, picture: props.picture }),
    [members, selecting, props.picture],
  );
  const leadWidth =
    lead.fold || lead.tick || lead.picture !== null
      ? 12 + (lead.fold ? 32 : 0) + (lead.tick ? 28 : 0) + (lead.picture === null ? 0 : thumbWidth(lead.picture) + 12)
      : 0;
  const widthOf = (def: FieldDef) => widths[def.id] ?? def.width ?? USUAL_WIDTH;
  const width = leadWidth + columns.reduce((sum, def) => sum + widthOf(def), 0);
  // stacked: the linked fields the title (the first column where none is), the rest the facts under it
  const linkFields = props.linkFields;
  const stack = useMemo(() => {
    if (!stacked) return null;
    const named = columns.filter((def) => linkFields.includes(def.id));
    const title = named.length > 0 ? named : columns.slice(0, 1);
    return { title, facts: columns.filter((def) => !title.includes(def)) };
  }, [stacked, columns, linkFields]);
  const panel = useOpenInPanel();
  const open = (row: Row, keys = false) => {
    if (panel !== null) panel(row.id, { keepFocus: keys });
    else navigate(props.rowHref(row));
  };
  const onToggle = useCallback((key: string, model: boolean) => {
    if (model) setUnfolded((before) => toggled(before, key));
    else setFolded((before) => toggled(before, key));
  }, []);
  const tick = useCallback((id: string) => compare?.toggle(id), [compare]);

  const onKeyDown = (e: KeyboardEvent<HTMLTableElement>) => {
    if (e.target !== e.currentTarget || e.altKey || e.ctrlKey || e.metaKey) return;
    const page = Math.max(1, Math.floor(((scroller.current?.clientHeight ?? 400) - control) / rowHeight) - 1);
    const by = { ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page, Home: -lines.length, End: lines.length }[
      e.key
    ];
    if (by !== undefined) {
      e.preventDefault();
      const next = Math.max(0, Math.min(lines.length - 1, (active < 0 ? (by > 0 ? -1 : lines.length) : active) + by));
      setActive(next);
      virtual.reveal(next);
      // with a product type open in the panel, the panel follows the marked row
      const now = lines[next];
      if (props.selected !== null && panel !== null && now?.kind === "rows" && now.rows[0] !== undefined)
        panel(now.rows[0].id, { keepFocus: true });
      return;
    }
    const line = lines[active];
    if (line === undefined) return;
    const row = line.kind === "rows" ? line.rows[0] : undefined;
    const fold = line.kind === "group" ? line.group.path : null;
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      if (fold !== null) onToggle(fold, false);
      else if (row !== undefined && (e.key === " " || selecting)) compare?.toggle(row.id);
      else if (row !== undefined) open(row, true);
    } else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      const isOpen = line.kind === "group" ? line.open : line.model?.open;
      if (isOpen === undefined) return;
      e.preventDefault();
      if ((e.key === "ArrowRight") !== isOpen) onToggle(fold ?? row?.id ?? "", fold === null);
    }
  };
  const first = virtual.items[0];
  const last = virtual.items.at(-1);
  const top = first?.start ?? 0;
  const bottom = last === undefined ? 0 : virtual.total - last.start - last.size;
  const span = (stacked ? 1 : columns.length) + (leadWidth > 0 ? 1 : 0);

  return (
    <div
      ref={scroller}
      data-scroller="list"
      // the rows in view come and go as it scrolls: the browser keeps no row in place
      style={{ overflowAnchor: "none" }}
      className="relative min-h-0 flex-1 overflow-auto overscroll-contain"
    >
      <table
        role="grid"
        aria-label={props.label}
        aria-rowcount={lines.length + 1}
        aria-activedescendant={active >= 0 ? `${prefix}-${active}` : undefined}
        tabIndex={0}
        onKeyDown={onKeyDown}
        data-testid="table"
        data-selecting={selecting}
        style={stacked ? { width: "100%" } : { width, minWidth: "100%" }}
        className={cn(
          interactive({ focus: "inside", icon: "none", dim: false }),
          "table-fixed border-separate border-spacing-0 text-left text-body",
        )}
        onClickCapture={(e) => {
          // while selecting, a press anywhere on a row (its links too) ticks it; a press the browser takes still opens
          // a new tab
          const tr = (e.target as HTMLElement).closest<HTMLElement>("tr[data-row]");
          if (!selecting || tr === null || forBrowser(e)) return;
          if ((e.target as HTMLElement).closest("input, button") !== null) return;
          e.preventDefault();
          e.stopPropagation();
          setActive(lines.findIndex((l) => l.kind === "rows" && l.rows[0]?.id === tr.dataset.row && l.member !== true));
          compare.toggle(tr.dataset.row ?? "");
        }}
        onClick={(e) => {
          const tr = (e.target as HTMLElement).closest<HTMLElement>("tr[data-row]");
          if (tr === null) return;
          const at = lines.findIndex((l) => l.kind === "rows" && l.rows[0]?.id === tr.dataset.row);
          setActive(at);
          const line = lines[at];
          const row = line?.kind === "rows" ? line.rows[0] : undefined;
          // a press on the row opens it; controls and links act on their own, and a selection of text stays
          if (row === undefined || e.defaultPrevented) return;
          if ((e.target as HTMLElement).closest("a, input, button, label") !== null) return;
          if (window.getSelection()?.toString() !== "") return;
          if (forBrowser(e)) window.open(props.rowHref(row), "_blank", "noopener");
          else open(row);
        }}
        onAuxClick={(e) => {
          const tr = (e.target as HTMLElement).closest<HTMLElement>("tr[data-row]");
          const row = rowsOfLines(lines).find((r) => r.id === tr?.dataset.row);
          if (e.button !== 1 || row === undefined || (e.target as HTMLElement).closest("a") !== null) return;
          e.preventDefault();
          window.open(props.rowHref(row), "_blank", "noopener");
        }}
      >
        <colgroup>
          {leadWidth > 0 ? <col style={{ width: leadWidth }} /> : null}
          {stacked ? <col /> : columns.map((def) => <col key={def.id} style={{ width: widthOf(def) }} />)}
        </colgroup>
        {/* stacked, one heading naming the columns, read out alone: the toolbar's Sort sorts */}
        <thead className={stacked ? "sr-only" : "sticky top-0 z-(--z-raised) bg-background"}>
          <tr aria-rowindex={1} style={{ height: control }}>
            {leadWidth > 0 ? (
              <th scope="col" className="sticky left-0 bg-background shadow-[inset_0_-1px_0_var(--border)]">
                <span className="sr-only">Row</span>
              </th>
            ) : null}
            {stacked ? <th scope="col">{columns.map((def) => def.title).join(", ")}</th> : null}
            {(stacked ? [] : columns).map((def) => {
              const at = sort.findIndex((k) => k.field === def.id);
              const key = sort[at];
              return (
                <th
                  key={def.id}
                  scope="col"
                  // the primary key's column alone: a grid has one sorted column at a time
                  {...(key === undefined || at > 0
                    ? {}
                    : { "aria-sort": key.desc ? ("descending" as const) : ("ascending" as const) })}
                  className="relative p-0 text-note font-normal text-muted-foreground shadow-[inset_0_-1px_0_var(--border)]"
                >
                  <button
                    type="button"
                    data-sort={def.id}
                    // its name whole (a narrow column cuts it), and what it holds
                    title={def.doc === "" ? def.title : `${def.title}: ${plainDoc(def.doc)}`}
                    onClick={(e) => props.onSort(def.id, e.shiftKey)}
                    className={cn(
                      interactive({ focus: "inside" }),
                      "flex h-control w-full min-w-0 items-center gap-1 px-3 text-left hover:text-foreground",
                      def.type === "number" && "justify-end",
                      key !== undefined && "text-foreground",
                    )}
                  >
                    <span className="truncate">{def.title}</span>
                    {key === undefined ? null : (
                      <span className="flex shrink-0 items-center">
                        {key.desc ? (
                          <ArrowDownIcon aria-hidden="true" className="size-icon-xs" />
                        ) : (
                          <ArrowUpIcon aria-hidden="true" className="size-icon-xs" />
                        )}
                        {sort.length > 1 ? <span className="text-micro tabular-nums">{at + 1}</span> : null}
                      </span>
                    )}
                  </button>
                  <Splitter
                    label={`Resize the column ${def.title}`}
                    value={widthOf(def)}
                    min={MIN_WIDTH}
                    max={MAX_WIDTH}
                    onChange={(w) => props.onResize(def.id, w)}
                    onReset={() => props.onResize(def.id, def.width ?? USUAL_WIDTH)}
                    className="absolute inset-y-1.5 right-0"
                  />
                </th>
              );
            })}
          </tr>
        </thead>
        <tbody>
          {top > 0 ? (
            <tr aria-hidden="true" style={{ height: top }}>
              <td colSpan={span} />
            </tr>
          ) : null}
          {virtual.items.map(({ index, size: height }) => {
            const line = lines[index];
            if (line === undefined) return null;
            const row = line.kind === "rows" ? line.rows[0] : undefined;
            return (
              <TableRow
                key={
                  line.kind === "group"
                    ? `g${line.group.path}`
                    : `${line.member === true ? "m" : ""}${row?.id ?? index}`
                }
                line={line}
                id={`${prefix}-${index}`}
                rowIndex={index + 2}
                height={height}
                columns={columns}
                lead={lead}
                stack={stack}
                span={span}
                title={line.kind === "group" ? props.groupTitle(line.group) : ""}
                href={row === undefined ? "" : props.rowHref(row)}
                linkFields={props.linkFields}
                cells={props.cells}
                unread={props.unread}
                marked={index === active}
                selected={props.selected !== null && row?.id === props.selected}
                ticked={row !== undefined && compare?.has(row.id) === true}
                onToggle={onToggle}
                onTick={tick}
              />
            );
          })}
          {bottom > 0 ? (
            <tr aria-hidden="true" style={{ height: bottom }}>
              <td colSpan={span} />
            </tr>
          ) : null}
        </tbody>
      </table>
    </div>
  );
}
