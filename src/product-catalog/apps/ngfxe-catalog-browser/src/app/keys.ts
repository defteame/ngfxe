// SPDX-License-Identifier: MPL-2.0
// The page's one window key listener: the palette's keys (Ctrl+K, ⌘K on a Mac), and, while no overlay is open and no
// field has the keyboard, `g` then a letter (within a second) to go to a page, `/` to search and Escape to close what
// registered for it (`shared/lib/escape.ts`: the side panel). A key a part handled first (its default prevented) is
// left alone.

import { useEffect, useRef } from "react";

import { type KeyBinding, boundTo } from "@ngfxe/ui-kit/registry";
import { fieldHasKeyboard, overlayOpen } from "@ngfxe/ui-kit/overlay";

import { closeLatest } from "../shared/lib/escape.ts";

/** How long after `g` its letter counts, milliseconds. */
export const GO_WITHIN_MS = 1000;

const BINDINGS: readonly KeyBinding[] = [{ id: "palette", code: "KeyK", mod: true }];

export interface KeyActions {
  palette: () => void;
  /** Goes to the page of a letter; whether one is. */
  go: (letter: string) => boolean;
  search: () => void;
}

export function useKeys(actions: KeyActions): void {
  const latest = useRef(actions);
  useEffect(() => {
    latest.current = actions;
  });
  useEffect(() => {
    let armed = 0;
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      const act = latest.current;
      if (boundTo(e, BINDINGS) === "palette") {
        if (overlayOpen()) return;
        e.preventDefault();
        act.palette();
        return;
      }
      if (overlayOpen() || fieldHasKeyboard() || e.ctrlKey || e.metaKey || e.altKey) {
        armed = 0;
        return;
      }
      const goes = armed > 0 && Date.now() - armed < GO_WITHIN_MS;
      armed = 0;
      if (e.key === "Escape") {
        if (closeLatest()) e.preventDefault();
      } else if (e.key === "/") {
        e.preventDefault();
        act.search();
      } else if (e.key === "g" && !goes) {
        armed = Date.now();
      } else if (goes && act.go(e.key)) {
        e.preventDefault();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}
