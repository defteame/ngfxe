// SPDX-License-Identifier: MPL-2.0
// The one place where the page says what it has to say of the phone (`./StageNote.tsx`), whatever phone it is and
// whatever it does: a line at the stage's foot, over the bar on a phone's window, under the phone on a larger one. The
// phone gives it room for as long as it stands (`noteRoom` of `./docks.ts`), but not where it goes by itself in a moment
// (`passes`): no display and no key moves for that. Without a word in it, it has no room, whatever ended the last one.

import { createContext, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { useRail } from "../../../shared/layout/rail";
import { useDrawnHeight } from "./drawnHeight";
import styles from "./NoteStrip.module.css";

/** The strip as drawn; null before that, and where a view keeps what it says out of it. */
export const NoteStripContext = createContext<HTMLElement | null>(null);

export interface NoteStrip {
  place: HTMLElement | null;
  /** How high it is as drawn at the stage's foot, CSS pixels. */
  height: number;
  /** All that stands in it goes by itself in a moment, or at the next tap. */
  passes: boolean;
  strip: ReactNode;
}

/** The side a hidden bar's tab lies on in the strip's corner (`../shell/BarTab.tsx`), and the room it is left there. */
const BESIDE_TAB = { foot: "pr-11", left: "pl-6", right: "" } as const;

/** Whether all that stands in `place` passes (`data-passing`). */
function usePasses(place: HTMLElement | null): boolean {
  const [passes, setPasses] = useState(false);
  useLayoutEffect(() => {
    if (place === null) return;
    const read = () => {
      setPasses(place.childElementCount > 0 && [...place.children].every((n) => n.hasAttribute("data-passing")));
    };
    read();
    const seen = new MutationObserver(read);
    seen.observe(place, { childList: true });
    return () => {
      seen.disconnect();
    };
  }, [place]);
  return passes;
}

/** The stage's strip. `tab`: the phone's bar is hidden to its tab. */
export function useNoteStrip(tab: boolean): NoteStrip {
  const box = useRef<HTMLDivElement | null>(null);
  const [place, setPlace] = useState<HTMLElement | null>(null);
  const rail = useRail();
  const height = useDrawnHeight(box, true, place);
  const passes = usePasses(place);
  const beside = tab ? BESIDE_TAB[rail ?? "foot"] : "";
  const strip = useMemo(
    () => (
      <div
        ref={(el) => {
          box.current = el;
          setPlace(el);
        }}
        className={cn(
          "absolute inset-x-0 bottom-0 z-(--z-raised) bg-popover text-popover-foreground hairline-t",
          styles.strip,
          beside,
        )}
        // nothing of it is the phone's
        onPointerDown={(e) => {
          e.stopPropagation();
        }}
        data-note-strip=""
        data-toast-clear=""
      />
    ),
    [beside],
  );
  return { place, height, passes, strip };
}
