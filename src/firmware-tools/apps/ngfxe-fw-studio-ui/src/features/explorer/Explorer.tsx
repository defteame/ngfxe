// SPDX-License-Identifier: MPL-2.0
// The explorer: a virtual tree over the core's windows. A spacer the tree's height holds the window's rows; the page
// asks for the window in view (`tree_view`) as it scrolls, a frame at a time. The rows are the core's (`row_view`). A
// click selects, a double click or the disclosure toggles, "… N more" lists the next page. ARIA's tree: each row a
// treeitem with its level, expanded and selected states, named by its label.

import { ChevronDownIcon, ChevronRightIcon, FolderOpenIcon, Loader2Icon } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useStore } from "zustand";

import type { Row, Tone } from "@ngfxe/fw-studio-client";

import { badgeGround, badgeVariants } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@ngfxe/ui-kit/components/empty";
import { cn } from "@ngfxe/ui-kit/utils";
import { can, type StudioStore } from "../../store/store";

/** A row's height, CSS pixels. */
const ROW_HEIGHT = 22;
/** Rows asked beyond the view, above and below. */
const OVERSCAN = 20;
/** The tallest spacer laid out (a browser's largest element); past it the rows are scaled into it. */
const MAX_SPACER = 8_000_000;

/** A tag's look: the kit's badge with its tone's edge, in the code's face; privacy (the studio's own tone) drawn the
 *  same way in its colour. */
function toneClass(t: Tone): string {
  switch (t) {
    case "ok":
      return badgeVariants({ variant: "success", edge: true });
    case "warn":
      return badgeVariants({ variant: "warning", edge: true });
    case "err":
      return badgeVariants({ variant: "destructive", edge: true });
    case "privacy":
      return cn(badgeVariants({ variant: "outline", edge: true }), "border-privacy/30 bg-privacy/12 text-privacy");
    default:
      return badgeVariants({ variant: "outline", edge: true });
  }
}

function TreeRow({
  row,
  index,
  top,
  onSelect,
  onToggle,
}: {
  row: Row;
  index: number;
  top: number;
  onSelect: (i: number) => void;
  onToggle: (i: number) => void;
}) {
  const disclosure = row.expandable ? (
    <button
      type="button"
      tabIndex={-1}
      aria-label={`${row.expanded ? "Collapse" : "Expand"} ${row.label}`}
      aria-expanded={row.expanded}
      className="relative grid size-4 shrink-0 place-items-center rounded-sm text-muted-foreground after:absolute after:-inset-1 hover:text-foreground"
      onClick={(e) => {
        e.stopPropagation();
        onToggle(index);
      }}
    >
      {row.expanded ? <ChevronDownIcon className="size-icon-xs" /> : <ChevronRightIcon className="size-icon-xs" />}
    </button>
  ) : (
    <span className="size-4 shrink-0" />
  );
  return (
    <div
      role="treeitem"
      id={`explorer-row-${String(index)}`}
      aria-level={row.depth + 1}
      aria-selected={row.selected}
      aria-expanded={row.expandable ? row.expanded : undefined}
      aria-label={row.label}
      title={row.tip || row.label}
      data-row={index}
      className={cn(
        "absolute right-0 left-0 flex cursor-default items-center gap-1 rounded-sm pr-1.5 text-body select-none hover:overlay-hover",
        // the chosen row says where one is, and navigation takes no accent: the neutral fill and no line, as the skin
        // editor's; the tree's focus on it, as the keys move it, the kit's ring inside it
        row.selected &&
          "bg-nav-current text-foreground group-focus-visible/tree:outline-(length:--focus-width) group-focus-visible/tree:outline-offset-(--focus-offset-inset) group-focus-visible/tree:outline-ring group-focus-visible/tree:outline-solid",
        row.kind === "failed" && "text-destructive",
      )}
      // its level's indent: the kit's, a level
      style={{
        top,
        height: ROW_HEIGHT,
        paddingLeft: `calc(var(--spacing) + ${String(row.depth)} * var(--spacing-indent))`,
      }}
      onClick={() => {
        onSelect(index);
      }}
      onDoubleClick={() => {
        onToggle(index);
      }}
    >
      {disclosure}
      {row.loading ? (
        <Loader2Icon aria-hidden="true" className="size-icon-xs shrink-0 animate-spin text-warning" />
      ) : null}
      <span className="min-w-0 truncate">{row.label}</span>
      {row.detail ? (
        <span
          className={cn(
            "min-w-0 flex-1 truncate text-note tabular-nums",
            row.selected ? "text-foreground" : "text-muted-foreground",
          )}
        >
          {row.detail}
        </span>
      ) : null}
      <span className="ml-auto flex shrink-0 items-center gap-1 pl-2">
        {row.badges.map((b, k) => (
          <span key={k} className={row.selected ? badgeGround : "flex shrink-0"}>
            <span title={b.tip} aria-label={`${b.text}: ${b.tip}`} className={cn(toneClass(b.tone), "font-mono")}>
              {b.text}
            </span>
          </span>
        ))}
      </span>
    </div>
  );
}

export function Explorer({ store, onOpen }: { store: StudioStore; onOpen: () => void }) {
  const rows = useStore(store, (s) => s.rows);
  const first = useStore(store, (s) => s.first);
  const total = useStore(store, (s) => s.total);
  const scrollTo = useStore(store, (s) => s.scrollTo);
  const ready = useStore(store, (s) => s.ready);
  const pageFiles = useStore(store, (s) => can(s, "page_files"));
  const roots = useStore(store, (s) => s.status?.roots ?? 0);
  const box = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 400 });
  // past the largest element a browser lays out, a pixel of the spacer is more than a pixel of rows
  const scale = Math.max(1, (total * ROW_HEIGHT) / MAX_SPACER);
  const rowTop = (i: number) => (i * ROW_HEIGHT) / scale;

  // the window the page asks for: the rows in view and a screen's worth around them, at most once a frame
  const asked = useRef({ first: -1, count: -1 });
  useEffect(() => {
    if (!ready) return;
    const shown = Math.ceil(view.height / ROW_HEIGHT) + 1;
    const at = Math.floor((view.top * scale) / ROW_HEIGHT);
    const f = Math.max(0, at - OVERSCAN);
    const count = shown + 2 * OVERSCAN;
    if (asked.current.first === f && asked.current.count === count) return;
    const id = requestAnimationFrame(() => {
      asked.current = { first: f, count };
      store.getState().send({ type: "tree_view", first: f, count });
    });
    return () => {
      cancelAnimationFrame(id);
    };
  }, [store, view, scale, ready]);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => {
      setView({ top: el.scrollTop, height: el.clientHeight || 400 });
    };
    measure();
    const ro = typeof ResizeObserver === "function" ? new ResizeObserver(measure) : null;
    ro?.observe(el);
    return () => ro?.disconnect();
  }, [roots]);

  // a row brought into view a third of the way down, once
  useEffect(() => {
    const el = box.current;
    if (scrollTo === null || !el) return;
    const y = rowTop(scrollTo) - el.clientHeight / 3;
    el.scrollTop = Math.max(0, y);
    store.setState({ scrollTo: null });
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the row's place is read once, when asked
  }, [scrollTo, store]);

  const onSelect = useCallback(
    (i: number) => {
      store.getState().send({ type: "select_row", row: i });
    },
    [store],
  );
  const onToggle = useCallback(
    (i: number) => {
      store.getState().send({ type: "toggle_row", row: i });
    },
    [store],
  );

  if (roots === 0 && total === 0) {
    return (
      // as tall as the explorer, its words centred; stacked over the views (a narrow window) without its sign, so it
      // fits the explorer's height, and scrolled within it where the explorer is made shorter still
      <div className="grid h-full overflow-auto">
        <Empty>
          <EmptyHeader>
            <EmptyMedia className="@max-2xl/studio:hidden">
              <FolderOpenIcon />
            </EmptyMedia>
            <EmptyTitle>Open a file</EmptyTitle>
            <EmptyDescription>
              {pageFiles ? "Or drop one here. It never leaves this tab." : "Or drop one here."}
            </EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <Button size="sm" onClick={onOpen}>
              Open…
            </Button>
          </EmptyContent>
        </Empty>
      </div>
    );
  }
  const active = rows.findIndex((r) => r.selected);
  return (
    <div
      ref={box}
      role="tree"
      aria-label="Explorer"
      aria-multiselectable="false"
      // one tab stop: the arrow keys walk it (`keys.ts`), and the row they reach is its active descendant
      tabIndex={0}
      aria-activedescendant={active < 0 ? undefined : `explorer-row-${String(first + active)}`}
      className={cn(
        "group/tree relative h-full overflow-auto outline-none",
        active < 0 && interactive({ focus: "inside" }),
      )}
      onScroll={(e) => {
        const el = e.currentTarget;
        setView({ top: el.scrollTop, height: el.clientHeight || 400 });
      }}
    >
      <div style={{ height: Math.min(total * ROW_HEIGHT, MAX_SPACER) + 4 }} className="relative">
        {rows.map((r, k) => (
          <TreeRow
            key={first + k}
            row={r}
            index={first + k}
            top={rowTop(first + k) + 2}
            onSelect={onSelect}
            onToggle={onToggle}
          />
        ))}
      </div>
    </div>
  );
}
