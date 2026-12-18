// SPDX-License-Identifier: MPL-2.0
// A table of thousands of rows: only those in view are drawn, each at its place in a box the table's height. One tab
// stop: the arrows, the page keys, Home and End move the choice, Enter opens it. ARIA's grid, a row its own cells.

import { useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { cn } from "@ngfxe/ui-kit/utils";

/** The least height a list is given, CSS pixels: a few rows, in a window too low for more. */
export const FEW_ROWS = 288;
/** Rows drawn beyond the view, above and below. */
const OVERSCAN = 8;

export function Rows<T>({
  label,
  items,
  height,
  head,
  chosen,
  keyOf,
  choosable = () => true,
  onChoose,
  onOpen,
  children,
}: {
  label: string;
  items: readonly T[];
  /** A row's height, CSS pixels. */
  height: number;
  /** The columns' names, over the rows. */
  head?: ReactNode;
  /** The chosen row's index (-1: none). */
  chosen: number;
  keyOf: (item: T) => string;
  /** Whether a row can be chosen (a heading cannot). */
  choosable?: (item: T) => boolean;
  onChoose: (item: T) => void;
  onOpen?: (item: T) => void;
  /** A row's cells, on the chosen row's fill or not. */
  children: (item: T, chosen: boolean) => ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 400 });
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
  }, []);

  // the chosen row kept in sight as it changes, wherever it was chosen (the tree, the keys)
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || chosen < 0) return;
    const top = chosen * height;
    if (top < el.scrollTop) el.scrollTop = top;
    else if (top + height > el.scrollTop + el.clientHeight) el.scrollTop = top + height - el.clientHeight;
  }, [chosen, height]);

  const first = Math.max(0, Math.floor(view.top / height) - OVERSCAN);
  const last = Math.min(items.length, Math.ceil((view.top + view.height) / height) + OVERSCAN);
  const page = Math.max(1, Math.floor(view.height / height) - 1);

  /** The choosable row nearest `to`, looking the way the choice moves. */
  const move = (to: number, step: 1 | -1) => {
    for (let i = Math.min(Math.max(to, 0), items.length - 1); i >= 0 && i < items.length; i += step) {
      const item = items[i];
      if (item !== undefined && choosable(item)) {
        onChoose(item);
        return;
      }
    }
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const item = items[chosen];
    if (e.key === "ArrowDown") move(chosen + 1, 1);
    else if (e.key === "ArrowUp") move(chosen < 0 ? 0 : chosen - 1, chosen < 0 ? 1 : -1);
    else if (e.key === "PageDown") move(chosen + page, 1);
    else if (e.key === "PageUp") move(chosen - page, -1);
    else if (e.key === "Home") move(0, 1);
    else if (e.key === "End") move(items.length - 1, -1);
    else if (e.key === "Enter" && item !== undefined && onOpen) onOpen(item);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-lg border">
      {head}
      <div
        ref={box}
        role="grid"
        aria-label={label}
        aria-rowcount={items.length}
        tabIndex={0}
        aria-activedescendant={chosen >= first && chosen < last ? `row-${label}-${String(chosen)}` : undefined}
        className={cn(
          "relative min-h-0 flex-1 overflow-x-hidden overflow-y-auto",
          interactive({ focus: "inside", icon: "none", dim: false }),
        )}
        onScroll={(e) => {
          setView({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight || 400 });
        }}
        onKeyDown={onKeyDown}
      >
        <div className="relative" style={{ height: items.length * height }}>
          {items.slice(first, last).map((item, k) => {
            const i = first + k;
            const on = choosable(item);
            return (
              <div
                key={keyOf(item)}
                id={`row-${label}-${String(i)}`}
                role="row"
                aria-rowindex={i + 1}
                aria-selected={on ? i === chosen : undefined}
                data-chosen={i === chosen ? "" : undefined}
                className={cn(
                  "absolute inset-x-0 flex cursor-default items-center px-3 text-body select-none",
                  // the choice is the explorer's beside it and says where one is: the same neutral fill and no line
                  on && i === chosen && "bg-nav-current",
                  on && "hover:overlay-hover",
                )}
                style={{ top: i * height, height }}
                onClick={() => {
                  if (on) onChoose(item);
                }}
                onDoubleClick={() => {
                  if (on) onOpen?.(item);
                }}
              >
                {children(item, on && i === chosen)}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
