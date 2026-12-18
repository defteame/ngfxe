// SPDX-License-Identifier: MPL-2.0
// The running phone while it is off for a change of its memory card (`../../../store/files.ts`): over its screen, what is
// being done, the line *Phone content* says too, with its spinner. Its screens are dark meanwhile, as a phone's are with
// its battery out (the stage darkens them: `cardOffScreens`). Gone once the card is changed: the phone then starts again
// by itself, and its state says so.

import { useLayoutEffect, useState, type RefObject } from "react";

import { Callout, Spinner } from "@ngfxe/ui-kit/components/form";

import { useApp } from "../../../store/context";

/** What darkens the phone's screens while it is off for its card, on the phone's box: every screen's drawing black. */
export const cardOffScreens = "[&_[data-lcd]]:brightness-0";

/** What is being done to the card while the running phone is off for it; null otherwise. */
export function useCardOff(): string | null {
  return useApp((s) => (s.phone?.off === true ? s.cardDoing : null));
}

/** Where the note stands in the phone's box (`box`, CSS pixels from its corner): over the middle of its main screen,
 *  else a third of the way down the phone. */
function noteAt(box: HTMLElement): { x: number; y: number } {
  const r = box.getBoundingClientRect();
  // the box's own pixels, whatever scale its motion draws it at
  const k = box.offsetWidth > 0 ? r.width / box.offsetWidth : 1;
  const lcd = box.querySelector("[data-lcd]")?.getBoundingClientRect();
  if (lcd === undefined || k === 0) return { x: box.offsetWidth / 2, y: box.offsetHeight / 3 };
  return { x: (lcd.left - r.left + lcd.width / 2) / k, y: (lcd.top - r.top + lcd.height / 2) / k };
}

/** The note over the phone (`box`: the phone's box, which it is drawn in) while it is off for its card; none while the
 *  menu's sheet lies over the page (`covered`), the phone dimmed under it, where *Phone content* says it in the sheet. */
export function CardOff({ box, covered }: { box: RefObject<HTMLElement | null>; covered: boolean }) {
  const shown = useCardOff();
  const doing = covered ? null : shown;
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  useLayoutEffect(() => {
    const b = box.current;
    if (doing === null || b === null) return;
    const place = () => {
      setAt(noteAt(b));
    };
    place();
    const seen = new ResizeObserver(place);
    seen.observe(b);
    return () => {
      seen.disconnect();
    };
  }, [box, doing]);
  if (doing === null || at === null) return null;
  return (
    // the kit's callout as it is, on a ground of its own over the phone (the callout's tint alone would let the phone
    // show through), centred where the note stands
    <div
      className="pointer-events-none absolute z-(--z-raised) w-max max-w-80 -translate-x-1/2 -translate-y-1/2 rounded-lg bg-popover shadow-menu"
      style={{ left: `${String(at.x)}px`, top: `${String(at.y)}px` }}
      data-card-off=""
    >
      <Callout variant="primary" icon={<Spinner />} role="status">
        {doing}
      </Callout>
    </div>
  );
}
