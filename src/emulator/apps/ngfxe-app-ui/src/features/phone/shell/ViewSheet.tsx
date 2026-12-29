// SPDX-License-Identifier: MPL-2.0
// The phone's View sheet (a phone's window): the registry's `view` placement in a bottom sheet (the kit's
// `BottomSheet`, as tall as its rows), drawn compactly by the kit's `SheetBlocks` (the immersive view a switch, the
// size a stepper `[− │ Fit │ Real │ +]`, the look the system's list, the views a row of ticks), then its Appearance
// group (a phone's window has no Settings menu): the theme, accent and stage. Every control one height; it fits a 375 × 667 window.

import { useId } from "react";

import { SheetBlocks } from "@ngfxe/ui-kit/components/commands";
import { PanelHeader } from "@ngfxe/ui-kit/components/panel-header";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { BottomSheet, BottomSheetContent } from "@ngfxe/ui-kit/patterns/bottom-sheet";
import { opensWide } from "../../../model/skin/closeUp";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp } from "../../../store/context";
import { useItems } from "../registry/useItems";
import { SheetClose } from "./SheetClose";
import { ShownAsTiles } from "./ShownAsTiles";

/** The rows, made while the sheet is open: the view's, then the appearance's under their head. */
function Rows({ onChosen }: { onChosen: () => void }) {
  const head = useId();
  const appearance = useItems("appearance");
  const view = useItems("view");
  const arrangements = view.find((b) => b.id === "arrangement");
  return (
    <>
      {arrangements === undefined ? null : <ShownAsTiles items={arrangements.items} onChosen={onChosen} />}
      <SheetBlocks blocks={view.filter((b) => b !== arrangements)} />
      {appearance.length > 0 ? (
        <section aria-labelledby={head} className="mt-5 flex flex-col gap-1" data-view-appearance="">
          <SectionHead titleId={head}>Appearance</SectionHead>
          <SheetBlocks blocks={appearance} />
        </section>
      ) : null}
    </>
  );
}

/** The View sheet: `open`, `onOpenChange` its state; `focusStage`, where the keyboard goes as it closes. */
export function ViewSheet({
  open,
  onOpenChange,
  focusStage,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  focusStage: () => void;
}) {
  const { turned } = useShellLayout();
  const wide = useApp((s) => s.phone !== null && opensWide(s.phone.face));
  return (
    <BottomSheet open={open} onOpenChange={onOpenChange}>
      <BottomSheetContent
        title="View"
        data-view-sheet=""
        finalFocus={() => {
          focusStage();
          return false;
        }}
      >
        <PanelHeader
          title="View"
          actions={
            turned && wide ? (
              <SheetClose
                onClose={() => {
                  onOpenChange(false);
                }}
              />
            ) : null
          }
        />
        <div className="overflow-y-auto overscroll-contain px-pad pb-3">
          {open ? (
            <Rows
              onChosen={() => {
                onOpenChange(false);
              }}
            />
          ) : null}
        </div>
      </BottomSheetContent>
    </BottomSheet>
  );
}
