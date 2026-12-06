// SPDX-License-Identifier: MPL-2.0
// The structure's trees' keys, WAI-ARIA's tree pattern over the rows (`[role="treeitem"]`) of the tree
// the key is pressed in: Up and Down go to the row above and below, Home and End to the first and the last; Right
// opens a closed row or goes to its first row; Left folds an open row or goes to its parent (the nearest row above of
// a lesser level). A row reached is focused, then handed to the tree (`reached`: what it selects). The tree's own keys
// (`own`: its menu, Enter, F2, Delete…) are asked first, modifiers and all; a key typed in a field is the field's. A
// key taken goes no further.

import type { KeyboardEvent } from "react";

/** What a tree does with the keys. */
export interface TreeKeys {
  /** The row the keys went to, focused already. */
  readonly reached: (row: HTMLElement) => void;
  /** The row opened or folded. */
  readonly open: (row: HTMLElement, open: boolean) => void;
  /** The tree's own key on the row focused: whether it took it. */
  readonly own: (e: KeyboardEvent<HTMLElement>, row: HTMLElement) => boolean;
}

/** The key `e` on the tree it was pressed in. */
export function treeKeyDown(e: KeyboardEvent<HTMLElement>, keys: TreeKeys): void {
  if ((e.target as HTMLElement).tagName === "INPUT") return;
  const rows = [...e.currentTarget.querySelectorAll<HTMLElement>('[role="treeitem"]')];
  const here = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>('[role="treeitem"]') ?? null;
  const i = here === null ? -1 : rows.indexOf(here);
  if (i < 0 || here === null) return;
  const goTo = (j: number): true => {
    const to = rows[Math.max(0, Math.min(j, rows.length - 1))];
    if (to !== undefined && to !== here) {
      to.focus();
      keys.reached(to);
    }
    return true;
  };
  const expanded = here.getAttribute("aria-expanded");
  // the pattern's own keys, pressed with no modifier: whether `key` is one
  const step = (key: string): boolean => {
    switch (key) {
      case "ArrowDown":
        return goTo(i + 1);
      case "ArrowUp":
        return goTo(i - 1);
      case "Home":
        return goTo(0);
      case "End":
        return goTo(rows.length - 1);
      case "ArrowRight":
        if (expanded === "false") keys.open(here, true);
        else if (expanded === "true") goTo(i + 1);
        return true;
      case "ArrowLeft": {
        if (expanded === "true") {
          keys.open(here, false);
          return true;
        }
        const level = Number(here.getAttribute("aria-level"));
        const parent = rows.slice(0, i).findLastIndex((r) => Number(r.getAttribute("aria-level")) < level);
        return parent < 0 || goTo(parent);
      }
      default:
        return false;
    }
  };
  const modified = e.altKey || e.ctrlKey || e.metaKey || e.shiftKey;
  if (!keys.own(e, here) && (modified || !step(e.key))) return;
  e.preventDefault();
  e.stopPropagation();
}
