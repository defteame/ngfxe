// SPDX-License-Identifier: MPL-2.0
// The facets in their place: a resizable column at the list's start, or a sheet from the start (from the bottom on a
// phone).

import type { ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { PanelHeader } from "@ngfxe/ui-kit/components/panel-header";
import { Sheet, SheetContent, SheetHeader, SheetTitle } from "@ngfxe/ui-kit/components/sheet";
import { Splitter } from "@ngfxe/ui-kit/components/splitter";
import { BottomSheet, BottomSheetContent } from "@ngfxe/ui-kit/patterns/bottom-sheet";

import { FILTERS_WIDTH } from "../../../store/prefs.ts";
import { useShellLayout } from "../../../shared/layout/ShellProvider.tsx";
import type { FacetsPlace as Place } from "./place.ts";

export function FacetsPlace({
  place,
  onRemoveAll,
  children,
}: {
  place: Place;
  /** Takes every facet and range off; null where none is set. */
  onRemoveAll: (() => void) | null;
  children: ReactNode;
}): ReactNode {
  const { shell } = useShellLayout();
  // always there, so the column's head keeps its height as filters come and go
  const actions = (
    <Button variant="ghost" size="sm" disabled={onRemoveAll === null} onClick={() => onRemoveAll?.()}>
      Remove all
    </Button>
  );
  if (place.docked) {
    if (!place.shown) return null;
    return (
      <>
        <aside
          aria-label="Filters"
          style={{ width: place.width }}
          className="flex min-h-0 max-w-[calc(100%-var(--chrome-panel))] shrink-0 flex-col"
        >
          <PanelHeader size="sm" title={<h3>Filters</h3>} actions={actions} />
          {children}
        </aside>
        <Splitter
          label="Resize the filters"
          value={place.width}
          min={200}
          max={480}
          onChange={place.setWidth}
          onReset={() => place.setWidth(FILTERS_WIDTH)}
        />
      </>
    );
  }
  if (shell === "phone") {
    return (
      <BottomSheet open={place.sheet} onOpenChange={place.setSheet}>
        <BottomSheetContent title="Filters" tall>
          <PanelHeader size="sm" title={<h3>Filters</h3>} actions={actions} />
          {children}
        </BottomSheetContent>
      </BottomSheet>
    );
  }
  return (
    <Sheet open={place.sheet} onOpenChange={place.setSheet}>
      <SheetContent side="left" aria-describedby={undefined}>
        <SheetHeader>
          <SheetTitle>Filters</SheetTitle>
        </SheetHeader>
        <div className="flex justify-end px-pad">{actions}</div>
        {children}
      </SheetContent>
    </Sheet>
  );
}
