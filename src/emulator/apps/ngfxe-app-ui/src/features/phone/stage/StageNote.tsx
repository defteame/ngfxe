// SPDX-License-Identifier: MPL-2.0
// A note over the phone, centred on its main screen, else a third of the way down the phone: what the phone waits for
// while it is off for its memory card (`./CardOff.tsx`) or cannot start (`./StorageNote.tsx`, `./EmptyBattery.tsx`). It
// takes no room of the phone's, and no pointer but on a button of its own.

import { useEffect, useState, type ComponentProps, type RefObject } from "react";

import { boxOf } from "@ngfxe/ui-kit/frame";
import { seenScreen } from "./stageGeometry";

/** Where the note stands in the phone's box (`box`, CSS pixels from its corner). */
function noteAt(box: HTMLElement): { x: number; y: number } {
  const r = boxOf(box);
  // the box's own pixels, whatever scale its motion draws it at
  const k = box.offsetWidth > 0 ? r.width / box.offsetWidth : 1;
  const lcd = boxOf(seenScreen(box));
  if (lcd === undefined || k === 0) return { x: box.offsetWidth / 2, y: box.offsetHeight / 3 };
  return { x: (lcd.left - r.left + lcd.width / 2) / k, y: (lcd.top - r.top + lcd.height / 2) / k };
}

/** The note `children` (the kit's callout) over the phone's box (`box`, which it is drawn in). */
export function StageNote({ box, children, ...props }: ComponentProps<"div"> & { box: RefObject<HTMLElement | null> }) {
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  // after the box is drawn too, where the note is there from the view's first drawing on
  useEffect(() => {
    const b = box.current;
    if (b === null) return;
    const place = () => {
      setAt(noteAt(b));
    };
    place();
    const seen = new ResizeObserver(place);
    seen.observe(b);
    return () => {
      seen.disconnect();
    };
  }, [box]);
  if (at === null) return null;
  return (
    // the kit's callout as it is, on a ground of its own over the phone (the callout's tint alone would let the phone
    // show through), centred where the note stands
    <div
      className="pointer-events-none absolute z-(--z-raised) w-max max-w-80 -translate-x-1/2 -translate-y-1/2 rounded-lg bg-popover shadow-menu"
      style={{ left: `${String(at.x)}px`, top: `${String(at.y)}px` }}
      {...props}
    >
      {children}
    </div>
  );
}
