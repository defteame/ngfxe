// SPDX-License-Identifier: MPL-2.0
// A row of the Structure panel's trees: a `treeitem` (level, open, selected, `data-node`) of fixed parts (twisty, lead
// dot or icon, words cut to one line, state marks, status, and a ⋯ that is never a tab stop and holds every action),
// its children in a `group` under it. Every row keeps the ⋯'s room (`reserve`) so statuses line up. A tree says where one
// is, and navigation takes no accent: the chosen row has the neutral fill (`--nav-current`) and all its words in the
// text's colour, the row the canvas shows a bar in it (`current`). Under a finger rows are 44 px tall. The keys are the
// tree's (`./PackageTree.tsx`, `./Checklist.tsx`).

import { ChevronDownIcon, ChevronRightIcon, type LucideIcon } from "lucide-react";
import {
  useRef,
  type MouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type SyntheticEvent,
} from "react";

import { Swatch } from "@ngfxe/ui-kit/components/swatch";
import { StatusDot } from "@ngfxe/ui-kit/components/status";
import { cn } from "@ngfxe/ui-kit/utils";

import { useTarget } from "./target";

/** Whether an event is the row's own: not a row's of its group under it. */
function own(e: SyntheticEvent<HTMLLIElement>): boolean {
  return (e.target as HTMLElement).closest('[role="treeitem"]') === e.currentTarget;
}

/** How long a finger holds a row still for its menu, milliseconds. */
const LONG_PRESS_MS = 500;

/** A row's state as its lead's dot: placed (filled), not placed (hollow), a fault (the destructive's ring). */
export type RowMark = "placed" | "unplaced" | "fault";

export function TreeRow({
  id,
  level,
  open,
  selected,
  current = false,
  tabStop,
  label,
  words,
  Icon,
  swatch,
  mark,
  marks,
  status,
  more,
  reserve = false,
  editing = false,
  dim = false,
  disabled = false,
  partner = false,
  dragging = false,
  drop,
  data,
  onPress,
  onToggle,
  onMenu,
  onDown,
  children,
}: {
  id: string;
  level: number;
  /** Whether its children are shown; undefined: it has none. */
  open?: boolean | undefined;
  selected: boolean;
  current?: boolean;
  tabStop: boolean;
  label: ReactNode;
  /** Its accessible name: what it is, what it holds, its state. */
  words: string;
  Icon?: LucideIcon | undefined;
  swatch?: string | null | undefined;
  /** Its state as a dot before its words. */
  mark?: RowMark | undefined;
  /** A state set on it, after its words (a hidden or locked list's glyph). */
  marks?: ReactNode;
  /** Its status at its end: what it holds, *Place*, an exception. */
  status?: ReactNode;
  /** Its ⋯. */
  more?: ReactNode;
  /** Whether its ⋯'s room is kept where it has none (the tree's rows have one). */
  reserve?: boolean;
  /** Whether its words are a field (renamed in place): the field takes the row, no status nor ⋯. */
  editing?: boolean;
  /** Whether it is drawn quiet (a list hidden on the canvas, and its rows). */
  dim?: boolean;
  /** Whether a press of it does nothing (a name the view leaves out selects nothing). */
  disabled?: boolean;
  /** Whether it is the selection's mirror partner's row (marked in the mirror's colour). */
  partner?: boolean;
  /** Whether it is the row a mouse drags (its drop line elsewhere). */
  dragging?: boolean;
  /** Where a row dragged over it goes: before it or after it (a line drawn there). */
  drop?: "before" | "after" | undefined;
  /** Its hooks on the page beside its id (`data-row`). */
  data?: Readonly<Record<`data-${string}`, string>>;
  onPress: (e: MouseEvent<HTMLLIElement>) => void;
  onToggle?: (() => void) | undefined;
  /** Its menu asked (a right-click, a finger's long press). */
  onMenu?: (() => void) | undefined;
  /** A pointer down on it (its own, not a button's): where a drag starts. */
  onDown?: ((e: ReactPointerEvent<HTMLLIElement>) => void) | undefined;
  children?: ReactNode;
}) {
  const { row: fingerRow, control: finger } = useTarget();
  const held = useRef<number | null>(null);
  const letGo = () => {
    if (held.current !== null) window.clearTimeout(held.current);
    held.current = null;
  };
  const wide = finger !== undefined;
  return (
    <li
      role="treeitem"
      aria-level={level}
      aria-expanded={open}
      aria-selected={selected}
      aria-label={words}
      aria-disabled={disabled ? true : undefined}
      tabIndex={tabStop ? 0 : -1}
      data-node={id}
      data-current={current ? "" : undefined}
      data-partner={partner ? "" : undefined}
      {...data}
      className="outline-none select-none no-callout [&:focus-visible>div]:outline-(length:--focus-width) [&:focus-visible>div]:outline-offset-(--focus-offset-inset) [&:focus-visible>div]:outline-ring [&:focus-visible>div]:outline-solid"
      // a press of the row itself, not of a child row or a button
      onClick={(e) => {
        if (!own(e) || (e.target as HTMLElement).closest("button, input") !== null) return;
        onPress(e);
      }}
      onContextMenu={(e) => {
        if (onMenu === undefined || !own(e)) return;
        e.preventDefault();
        onMenu();
      }}
      onPointerDown={(e) => {
        if (!own(e) || (e.target as HTMLElement).closest("input") !== null) return;
        if ((e.target as HTMLElement).closest("button") === null) onDown?.(e);
        // shaded while held, by a finger as by a mouse (`pressed:`, the kit's: held or `data-pressed`)
        if (!disabled) e.currentTarget.firstElementChild?.setAttribute("data-pressed", "");
        if (e.pointerType !== "touch" || onMenu === undefined) return;
        letGo();
        held.current = window.setTimeout(() => {
          held.current = null;
          onMenu();
        }, LONG_PRESS_MS);
      }}
      onPointerUp={(e) => {
        e.currentTarget.firstElementChild?.removeAttribute("data-pressed");
        letGo();
      }}
      onPointerCancel={(e) => {
        e.currentTarget.firstElementChild?.removeAttribute("data-pressed");
        letGo();
      }}
      onPointerLeave={(e) => {
        e.currentTarget.firstElementChild?.removeAttribute("data-pressed");
        letGo();
      }}
    >
      <div
        className={cn(
          // the row whose ⋯ menu is open shaded as under the pointer, the step laid over a chosen row's fill
          "relative flex min-h-control-sm min-w-0 items-center gap-1.5 rounded-sm border border-transparent pr-0.5 hover:overlay-hover has-[[data-state=open]]:overlay-hover pressed:overlay-pressed",
          selected && "bg-nav-current",
          partner && !selected && "border-mirror-border",
          // the row on the move outlined, its words as legible as ever
          dragging && "border-dashed border-muted-foreground",
          // a name edited in place: its field inset, its ring clear of the next row
          editing && "py-0.5",
          fingerRow,
        )}
        // its level's indent: the kit's, a level, past the current row's bar
        style={{ paddingLeft: `calc(var(--spacing) * 2 + ${String(level - 1)} * var(--spacing-indent))` }}
      >
        {current ? (
          <span aria-hidden="true" className="absolute inset-y-1.5 left-0.5 w-0.75 rounded-full bg-foreground" />
        ) : null}
        {drop === undefined ? null : (
          <span
            aria-hidden="true"
            data-drop={drop}
            className={cn(
              // between the rows, past the row's own edge: what a drop does is an action's, so in the accent
              "absolute inset-x-0 z-(--z-raised) h-0.5 rounded-full bg-primary",
              drop === "before" ? "-top-1" : "-bottom-1",
            )}
          />
        )}
        {/* a row with no children keeps a twisty's room, a narrow one: its words keep theirs */}
        {open === undefined ? (
          <span aria-hidden="true" className="-mr-1.5 w-4 shrink-0" />
        ) : (
          <button
            type="button"
            tabIndex={-1}
            aria-hidden="true"
            className={cn(
              "-mr-1.5 flex w-4 shrink-0 items-center justify-center self-stretch text-muted-foreground outline-none",
              wide && "w-5",
            )}
            // never the focus: a press leaves it where it was, so the next key draws no ring round the twisty
            onMouseDown={(e) => {
              e.preventDefault();
            }}
            onClick={() => onToggle?.()}
          >
            {open ? <ChevronDownIcon className="size-icon-xs" /> : <ChevronRightIcon className="size-icon-xs" />}
          </button>
        )}
        {mark === undefined ? null : (
          // its state's dot in an icon's cell, so a list's rows and their dots stand in one column
          <span aria-hidden="true" className="flex size-icon-sm shrink-0 items-center justify-center">
            <StatusDot
              tone={mark === "placed" ? "live" : mark === "fault" ? "error" : "quiet"}
              hollow={mark !== "placed"}
            />
          </span>
        )}
        {Icon === undefined ? null : (
          <Icon
            aria-hidden="true"
            className={cn("size-icon-sm shrink-0", current || selected ? "text-foreground" : "text-muted-foreground")}
          />
        )}
        {swatch === undefined || swatch === null ? null : <Swatch colour={swatch} />}
        <span
          className={cn(
            "min-w-0 flex-1 text-body",
            // one line under a pointer, cut, the whole name in a tooltip; under a finger two lines, then cut
            editing ? "flex" : fingerRow === undefined ? "truncate" : "line-clamp-2 break-words",
            current && "font-strong",
            dim && !selected && "text-muted-foreground",
          )}
          title={editing || typeof label !== "string" ? undefined : label}
        >
          {label}
        </span>
        {editing ? null : (
          <>
            {marks === undefined ? null : <span className="-my-1 flex shrink-0 items-center">{marks}</span>}
            {status === undefined ? null : (
              <span
                className={cn(
                  "flex shrink-0 items-center text-note tabular-nums",
                  selected ? "text-foreground" : "text-muted-foreground",
                )}
              >
                {status}
              </span>
            )}
            {more !== undefined ? (
              <span className="flex shrink-0 items-center">{more}</span>
            ) : reserve ? (
              <span aria-hidden="true" className="size-control-sm shrink-0" />
            ) : null}
          </>
        )}
      </div>
      {open === true && children !== undefined ? <ul role="group">{children}</ul> : null}
    </li>
  );
}
