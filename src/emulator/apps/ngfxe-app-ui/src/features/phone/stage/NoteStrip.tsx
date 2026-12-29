// SPDX-License-Identifier: MPL-2.0
// The strip over the bar of a phone's window, where the page says what it has to say of the phone (`./StageNote.tsx`):
// as wide as the stage, never on the phone's display. The stage gives it its own room while anything stands there and
// the phone what is left; without a word in it, it has none, whatever ended the last one.

import { createContext, useMemo, useRef, useState, type ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { useRail } from "../../../shared/layout/rail";
import { useDrawnHeight } from "./drawnHeight";

/** The strip, on a phone's window; null: each note stands over the phone's main screen, on a larger one. */
export const NoteStripContext = createContext<HTMLElement | null>(null);

export interface NoteStrip {
  place: HTMLElement | null;
  /** The room it takes at the stage's foot, CSS pixels. */
  height: number;
  strip: ReactNode;
}

/** The side a hidden bar's tab lies on in the strip's corner (`../shell/BarTab.tsx`), and the room it is left there. */
const BESIDE_TAB = { foot: "pr-11", left: "pl-6", right: "" } as const;

/** The stage's strip. `on`: a phone's window, whose notes stand in it; `tab`: the bar is hidden to its tab. */
export function useNoteStrip(on: boolean, tab: boolean): NoteStrip {
  const box = useRef<HTMLDivElement | null>(null);
  const [place, setPlace] = useState<HTMLElement | null>(null);
  const rail = useRail();
  const height = useDrawnHeight(box, on, place);
  const beside = tab ? BESIDE_TAB[rail ?? "foot"] : "";
  const strip = useMemo(
    () =>
      on ? (
        <div
          ref={(el) => {
            box.current = el;
            setPlace(el);
          }}
          className={cn(
            "absolute inset-x-0 bottom-0 z-(--z-raised) bg-popover text-popover-foreground hairline-t empty:hidden",
            beside,
          )}
          // nothing of it is the phone's
          onPointerDown={(e) => {
            e.stopPropagation();
          }}
          data-note-strip=""
          data-toast-clear=""
        />
      ) : null,
    [on, beside],
  );
  return { place: on ? place : null, height, strip };
}
