// SPDX-License-Identifier: MPL-2.0
// The phone's View sheet (a phone's window): the registry's `view` placement in a bottom sheet (the kit's
// `BottomSheet`, as tall as its rows), drawn compactly by the kit's `SheetBlocks` (the ways the phone is shown rows of
// their own, the immersive view a switch, the size a stepper `[− │ Fit │ Real │ +]`, the look the system's list, the
// views a row of ticks), then its Appearance group (a phone's window has no Settings menu): the theme, accent and stage.
// Every control one height; it fits a 375 × 667 window. On a page on its side it is a panel at that side
// (`./sheetSide.ts`), with a cross in place of its handle (`./SheetClose.tsx`).

import { useId, useMemo } from "react";

import { SheetBlocks } from "@ngfxe/ui-kit/components/commands";
import { PanelHeader } from "@ngfxe/ui-kit/components/panel-header";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { BottomSheet, BottomSheetContent } from "@ngfxe/ui-kit/patterns/bottom-sheet";
import { keyboardUnder } from "../../../model/skin/shownAs";
import { useApp } from "../../../store/context";
import { useItems } from "../registry/useItems";
import { HEAD_END, SheetClose } from "./SheetClose";
import { useSideOfSheet } from "./sheetSide";
import { waySigns } from "./waySigns";

/** The rows, made while the sheet is open: the view's, then the appearance's under their head; the sheet gives way to a
 *  way chosen (`onChosen`). */
function Rows({ onChosen }: { onChosen: () => void }) {
  const head = useId();
  const appearance = useItems("appearance");
  const view = useItems("view");
  const keyboard = useApp((s) => s.phone !== null && keyboardUnder(s.phone.face));
  const rows = useMemo(
    () =>
      view.map((b) =>
        b.id !== "shown-as"
          ? b
          : {
              ...b,
              items: b.items.map((i) => ({
                ...i,
                run: () => {
                  onChosen();
                  i.run();
                },
              })),
            },
      ),
    [view, onChosen],
  );
  return (
    <>
      <SheetBlocks blocks={rows} signs={waySigns(keyboard)} />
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
  const side = useSideOfSheet("[data-view-sheet]", open);
  return (
    <BottomSheet open={open} onOpenChange={onOpenChange} side={side}>
      <BottomSheetContent
        title="View"
        bleed
        data-view-sheet=""
        finalFocus={() => {
          focusStage();
          return false;
        }}
      >
        <PanelHeader
          title="View"
          actions={
            <span className={HEAD_END}>
              <SheetClose
                onClose={() => {
                  onOpenChange(false);
                }}
              />
            </span>
          }
        />
        <div className="mb-(--sheet-foot) scroll-fade overflow-y-auto overscroll-contain px-sheet pb-3">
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
