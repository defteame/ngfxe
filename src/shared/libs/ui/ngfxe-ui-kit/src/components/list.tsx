// SPDX-License-Identifier: MPL-2.0
// Lists of rows.
//
// - `List`: one bordered group, rows divided by hairlines that take no height. A row is a control's height with one
//   line, the card token's with two: an icon, its words (wrapping, never cut, a wrapped row taller by its lines) and an
//   end (a value, a switch, a key, a chevron). A row that does something is a button (`onClick`), its focus ring inside
//   the list, which clips outside.
// - `ActionList`, `ActionRow` (a model's flash images, the phone instances): one grid the rows share (CSS subgrid), so
//   the main actions and icon buttons line up whatever their words: a lead picture or icon (`lead`), the words, the
//   main action's column as wide as the widest action, the icon buttons' column kept on rows without them. In a narrow
//   list a row stacks, its action under its words. `RowWords`: a title in the strong weight with its tag, and a muted
//   line of facts joined by dots (one line under a mouse, two under a finger or in a narrow list). `RowIconButton`: an
//   icon alone at a row's end, its name also its tooltip.
// - `Rows`, `RowButton`: a section's actions with no box, under its label: an icon and words (a muted state word at the
//   end), a quiet fill under the pointer and while held, a control's height; optional hairlines between rows. The words
//   line up with the label; the fill reaches a step beyond them.

import { Slot } from "@radix-ui/react-slot";
import { createContext, Fragment, useContext, useState, type ComponentProps, type ReactNode } from "react";

import { cn } from "../utils";
import { Button } from "./button";
import { interactive } from "./interactive";
import { Tip, TooltipProvider } from "./tooltip";

/** One bordered group of rows (`asChild`: on the element inside, a `ul` or an `ol` of a page's own rows, each with
 *  `LIST_ROW_LINE`). */
function List({ asChild = false, className, ...props }: ComponentProps<"div"> & { asChild?: boolean }) {
  const Comp = asChild ? Slot : "div";
  return (
    <Comp
      data-slot="list"
      className={cn("flex flex-col overflow-hidden rounded-lg border border-border bg-card", className)}
      {...props}
    />
  );
}

/** A row's line in a list: the hairline over every row but the first, taking no height. */
const LIST_ROW_LINE = "hairline-t first:shadow-none";

type RowProps = {
  icon?: ReactNode;
  title: ReactNode;
  note?: ReactNode;
  end?: ReactNode;
  className?: string;
};

const ROW = `flex w-full min-w-0 items-center gap-3 px-row-x text-left ${LIST_ROW_LINE} [&>svg]:shrink-0`;

/** The room over and under a row's words: what the row's height leaves beside its one line, or its title and one line
 *  of its note, so words that wrap keep it and never reach the lines between rows. */
const ROOM = {
  line: "py-row-y",
  note: "py-[calc((var(--spacing-card)-var(--text-body--line-height)-var(--text-note--line-height))/2)]",
} as const;

function body(icon: ReactNode, title: ReactNode, note: ReactNode, end: ReactNode) {
  return (
    <>
      {icon ? (
        <span className="flex shrink-0 text-muted-foreground [&_svg:not([class*='size-'])]:size-icon-sm">{icon}</span>
      ) : null}
      <span data-slot="list-row-words" className={cn("flex min-w-0 flex-1 flex-col", note ? ROOM.note : ROOM.line)}>
        <span className="text-body wrap-break-word text-foreground">{title}</span>
        {note ? <span className="text-note text-muted-foreground">{note}</span> : null}
      </span>
      {end ? (
        <span className="ml-auto flex shrink-0 items-center gap-2 text-note text-muted-foreground">{end}</span>
      ) : null}
    </>
  );
}

/** A row that shows. */
function ListRow({ icon, title, note, end, className, ...props }: RowProps & Omit<ComponentProps<"div">, "title">) {
  return (
    <div data-slot="list-row" className={cn(ROW, note ? "min-h-card" : "min-h-control", className)} {...props}>
      {body(icon, title, note, end)}
    </div>
  );
}

/** A row that does something: hover and pressed as every control's, a ring inside the list. */
function ListButton({
  icon,
  title,
  note,
  end,
  className,
  ...props
}: RowProps & Omit<ComponentProps<"button">, "title">) {
  return (
    <button
      type="button"
      data-slot="list-row"
      className={cn(
        ROW,
        interactive({ focus: "inside", fill: "quiet", icon: "none" }),
        "transition-colors duration-(--dur-fast)",
        note ? "min-h-card" : "min-h-control",
        className,
      )}
      {...props}
    >
      {body(icon, title, note, end)}
    </button>
  );
}

/** Whether an action list's rows have a lead (a column of its own before their words). */
const Lead = createContext(false);

/** A list of action rows: one grid the rows share; narrow, each row stacks. `lead`: rows begin with a picture or an
 *  icon. Other props go to the `ul`. */
function ActionList({ className, lead = false, ...props }: ComponentProps<"ul"> & { lead?: boolean }) {
  return (
    <div
      data-slot="action-list"
      className={cn("@container/actions overflow-hidden rounded-lg border border-border bg-card", className)}
    >
      <Lead value={lead}>
        <ul
          className={cn(
            // its columns set apart by their cells' own room (12 px), so a column no row fills (no icons) takes none
            "grid",
            lead
              ? "grid-cols-[auto_minmax(0,1fr)_auto] @xl/actions:grid-cols-[auto_minmax(0,1fr)_auto_auto]"
              : "grid-cols-[minmax(0,1fr)_auto] @xl/actions:grid-cols-[minmax(0,1fr)_auto_auto]",
          )}
          {...props}
        />
      </Lead>
    </div>
  );
}

/** An action list's row: `lead` (its picture or icon), `info` (its words: `RowWords`), `action` (fills the action
 *  column; under the words in a narrow list), `icons` (its icon buttons, or none); `children`, anything else in it (a
 *  progress bar along its foot; the row is their positioned box). With `data-highlight` it is lit briefly (a row just
 *  added). */
function ActionRow({
  lead,
  info,
  action,
  icons,
  className,
  children,
  ...props
}: { lead?: ReactNode; info: ReactNode; action?: ReactNode; icons?: ReactNode } & ComponentProps<"li">) {
  const led = useContext(Lead);
  return (
    <li
      data-slot="action-row"
      className={cn(
        "relative col-span-full grid grid-cols-subgrid items-center gap-y-3 px-row-x py-2.5 hairline-t transition-colors duration-(--dur-linger) first:shadow-none has-[[data-state=open]]:bg-hover data-[highlight]:bg-selected",
        // a quiet badge's words are too faint on its tint over the lit row
        "data-[highlight]:[&_[data-slot=badge][data-variant=outline]]:text-foreground",
        className,
      )}
      {...props}
    >
      {led ? (
        <div className="col-start-1 row-start-1 flex shrink-0 items-center pr-3" data-slot="action-row-lead">
          {lead}
        </div>
      ) : null}
      <div className={cn("row-start-1 min-w-0", led ? "col-start-2" : "col-start-1")} data-slot="action-row-info">
        {info}
      </div>
      {action === undefined || action === null ? null : (
        <div
          className={cn(
            "row-start-2 grid @xl/actions:col-span-1 @xl/actions:row-start-1 @xl/actions:pl-3 [&>*]:w-full",
            led ? "col-span-2 col-start-2 @xl/actions:col-start-3" : "col-span-2 col-start-1 @xl/actions:col-start-2",
          )}
          data-slot="action-row-action"
        >
          {action}
        </div>
      )}
      <div
        className={cn(
          "row-start-1 flex justify-end gap-0.5",
          icons === undefined || icons === null ? null : "pl-3",
          led ? "col-start-3 @xl/actions:col-start-4" : "col-start-2 @xl/actions:col-start-3",
        )}
        data-slot="action-row-icons"
      >
        {icons}
      </div>
      {children}
    </li>
  );
}

/** A row's words: `title` in the strong weight, `tag` (a badge) after it, `meta` (its facts) on a muted line under it,
 *  joined by dots that never start a line; one line each under a mouse, two under a finger or in a narrow list (the
 *  facts from 28rem down, so a phone's window under a mouse cuts none of them). `tone="destructive"` for a line that
 *  says what is wrong. */
/** A row's title: cut under a pointer, its whole words in the kit's tooltip while it is cut (measured as the pointer
 *  comes over it); whole, and no tooltip, where it fits or wraps. Its own tooltip provider, so a row stands anywhere. */
function RowTitle({ title, className }: { title: ReactNode; className: string }) {
  const [cut, setCut] = useState(false);
  return (
    <TooltipProvider>
      <Tip tip={title} off={!cut}>
        <span
          data-slot="row-title"
          className={cn("min-w-0 text-body font-strong text-foreground", className)}
          onPointerEnter={(e) => {
            setCut(e.currentTarget.scrollWidth > e.currentTarget.clientWidth);
          }}
        >
          {title}
        </span>
      </Tip>
    </TooltipProvider>
  );
}

function RowWords({
  title,
  tag,
  meta,
  tone = "muted",
}: {
  title: ReactNode;
  tag?: ReactNode;
  meta?: ReactNode | readonly ReactNode[];
  tone?: "muted" | "destructive";
}) {
  const parts = (Array.isArray(meta) ? meta : [meta]).filter(
    (m: ReactNode) => m !== undefined && m !== null && m !== false && m !== "",
  );
  // one line under a pointer, cut, the whole words in a tooltip (the title's the kit's, the facts' the browser's);
  // wrapped whole under a finger or in a narrow row
  const lines = "truncate pointer-coarse:whitespace-normal @max-sm/actions:whitespace-normal";
  const metaLines = "truncate pointer-coarse:whitespace-normal @max-md/actions:whitespace-normal";
  const words = parts.every((m: ReactNode) => typeof m === "string" || typeof m === "number")
    ? parts.join(" · ")
    : undefined;
  return (
    <div data-slot="row-words" className="flex min-w-0 flex-col gap-0.5">
      {/* the tag on the title's first line, where the title wraps (by the words' baseline) */}
      <div className="flex min-w-0 items-baseline gap-2">
        <RowTitle title={title} className={lines} />
        {tag === undefined || tag === null ? null : <span className="flex shrink-0 items-center">{tag}</span>}
      </div>
      {parts.length === 0 ? null : (
        <p
          data-slot="row-meta"
          title={words}
          className={cn(
            "min-w-0 text-note",
            tone === "destructive" ? "text-destructive" : "text-muted-foreground",
            metaLines,
          )}
        >
          {/* each fact kept whole, its dot with it, so a wrapped line breaks only between facts */}
          {parts.map((m: ReactNode, k: number) => (
            <Fragment key={k}>
              {k > 0 ? " " : null}
              <span className="whitespace-nowrap">
                {k > 0 ? <span aria-hidden="true">{"· "}</span> : null}
                {m}
              </span>
            </Fragment>
          ))}
        </p>
      )}
    </div>
  );
}

/** An icon alone at a row's end (a row's ⋯ menu trigger): a quiet square named `label`, also its tooltip; it takes a
 *  trigger's props and ref (a menu's `MenuTrigger`). */
function RowIconButton({ label, children, ...props }: { label: string } & ComponentProps<typeof Button>) {
  return (
    <Tip tip={label}>
      <Button variant="ghost" size="icon-sm" aria-label={label} data-slot="row-icon-button" {...props}>
        {children}
      </Button>
    </Tip>
  );
}

/** Action rows with no box: `divided` puts a hairline between rows, inset to their words. */
function Rows({ className, divided = false, ...props }: ComponentProps<"div"> & { divided?: boolean }) {
  return (
    <div
      data-slot="rows"
      className={cn(
        "-mx-2 flex flex-col",
        divided &&
          "[&>*+*]:relative [&>*+*]:before:pointer-events-none [&>*+*]:before:absolute [&>*+*]:before:inset-x-2 [&>*+*]:before:top-0 [&>*+*]:before:h-px [&>*+*]:before:bg-border",
        className,
      )}
      {...props}
    />
  );
}

/** A row that does something: its icon, its words, `aside` a muted word at its end (its state, or why it cannot act);
 *  held (`data-down`), the pressed fill. Disabled, its icon and words are dimmed but not the row (Chrome hit-tests a
 *  layer with its own opacity a pixel past its edges, taking a pixel of the next row from a finger), nor the aside,
 *  which says why. */
function RowButton({
  icon,
  aside,
  children,
  className,
  ...props
}: { icon?: ReactNode; aside?: ReactNode } & ComponentProps<"button">) {
  return (
    <button
      type="button"
      data-slot="row-button"
      className={cn(
        interactive({ focus: "inside", fill: "quiet", icon: "none", dim: false }),
        "disabled:*:not-data-[slot=row-aside]:opacity-(--opacity-disabled)",
        "flex min-h-control w-full min-w-0 items-center gap-3 rounded-md px-2 py-row-y text-left text-body font-control text-foreground transition-colors duration-(--dur-fast) select-none data-[down]:overlay-pressed",
        className,
      )}
      {...props}
    >
      {icon ? (
        <span className="flex shrink-0 text-muted-foreground [&_svg:not([class*='size-'])]:size-icon-sm">{icon}</span>
      ) : null}
      <span className="min-w-0 flex-1">{children}</span>
      {aside ? (
        <span
          data-slot="row-aside"
          className="ml-auto flex shrink-0 items-center gap-1.5 pl-2 text-note text-muted-foreground"
        >
          {aside}
        </span>
      ) : null}
    </button>
  );
}

export { ActionList, ActionRow, LIST_ROW_LINE, List, ListButton, ListRow, RowButton, RowIconButton, Rows, RowWords };
