// SPDX-License-Identifier: MPL-2.0
// A table (the diagnostics' flags, the editor's shortcuts): a muted head at the note's size over a line, rows with a
// line under each, columns as wide as they need, the key column (`keyed`) never wrapped. A description is a muted
// second line in its cell (`CellNote`) or a row under it (`TableNote`, the row `joined` to it), never a tooltip. A
// table wider than its room scrolls across in its box.

import type { ComponentProps, ReactNode } from "react";

import { cn } from "../utils";

function Table({ className, ...props }: ComponentProps<"table">) {
  return (
    // room round it for a ring that stands apart (4 px), drawn back by a margin so it lines up as before: a focused
    // control at the box's scrolled edge keeps its whole ring
    <div data-slot="table-box" className="-mx-1 min-w-0 overflow-x-auto overscroll-x-contain px-1">
      <table
        data-slot="table"
        className={cn("w-full table-auto border-collapse text-left text-body", className)}
        {...props}
      />
    </div>
  );
}

function TableHeader({ className, ...props }: ComponentProps<"thead">) {
  return <thead data-slot="table-header" className={cn("border-b", className)} {...props} />;
}

function TableBody({ className, ...props }: ComponentProps<"tbody">) {
  return <tbody data-slot="table-body" className={className} {...props} />;
}

/** A row; `joined`, one whose description follows across the row under it (`TableNote`): no line between them. */
function TableRow({ className, joined = false, ...props }: ComponentProps<"tr"> & { joined?: boolean }) {
  return (
    <tr
      data-slot="table-row"
      className={cn("border-b align-top last:border-b-0", joined && "border-b-0 *:pb-0", className)}
      {...props}
    />
  );
}

/** A row's description across the whole row, under it (the row `joined`): a muted line, the row's line under it. */
function TableNote({ span, className, children }: { span: number; className?: string; children: ReactNode }) {
  return (
    <tr data-slot="table-note" className={cn("border-b last:border-b-0", className)}>
      <td colSpan={span} className="pt-0.5 pb-1.5">
        <CellNote>{children}</CellNote>
      </td>
    </tr>
  );
}

/** A column's head: the notes' size, muted; `keyed`, the key column's (as narrow as its widest key). */
function TableHead({ className, keyed = false, ...props }: ComponentProps<"th"> & { keyed?: boolean }) {
  return (
    <th
      data-slot="table-head"
      className={cn(
        "py-1.5 pr-4 text-note font-normal text-muted-foreground last:pr-0",
        keyed && "w-0 whitespace-nowrap",
        className,
      )}
      {...props}
    />
  );
}

/** A cell; `keyed`, the key column's (never wrapped). */
function TableCell({ className, keyed = false, ...props }: ComponentProps<"td"> & { keyed?: boolean }) {
  return (
    <td
      data-slot="table-cell"
      className={cn("py-1.5 pr-4 last:pr-0", keyed && "w-0 whitespace-nowrap", className)}
      {...props}
    />
  );
}

/** A cell's description, a muted line under its words. */
function CellNote({ className, ...props }: ComponentProps<"span">) {
  return <span data-slot="cell-note" className={cn("block text-note text-muted-foreground", className)} {...props} />;
}

export { CellNote, Table, TableBody, TableCell, TableHead, TableHeader, TableNote, TableRow };
