// SPDX-License-Identifier: MPL-2.0
// Where a list's facets stand: a column beside the list where there is room (its width, and whether it shows, kept in
// this browser), else a sheet. The palette's command shows or hides them from outside the list (`toggleFilters`).

import { useCallback, useEffect, useState } from "react";

import { usePref } from "../../../store/prefs.ts";
import { useShellLayout } from "../../../shared/layout/ShellProvider.tsx";

const listeners = new Set<() => void>();

/** Shows the filters, or hides them where they show. */
export function toggleFilters(): void {
  for (const l of listeners) l();
}

export interface FacetsPlace {
  /** A column beside the list, rather than a sheet. */
  docked: boolean;
  /** The column shows. */
  shown: boolean;
  /** The sheet is open. */
  sheet: boolean;
  setSheet: (open: boolean) => void;
  toggle: () => void;
  width: number;
  setWidth: (width: number) => void;
}

export function useFacetsPlace(): FacetsPlace {
  const { facets } = useShellLayout();
  const docked = facets === "dock";
  const [shown, setShown] = usePref("filters.shown");
  const [width, setWidth] = usePref("filters.width");
  const [sheet, setSheet] = useState(false);
  const toggle = useCallback(
    () => (docked ? setShown((before) => !before) : setSheet((open) => !open)),
    [docked, setShown],
  );
  useEffect(() => {
    listeners.add(toggle);
    return () => {
      listeners.delete(toggle);
    };
  }, [toggle]);
  return { docked, shown, sheet, setSheet, toggle, width, setWidth };
}
