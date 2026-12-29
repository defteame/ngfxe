// SPDX-License-Identifier: MPL-2.0
// What the page says of the phone on its stage: what it waits for while it is off for its memory card (`./CardOff.tsx`)
// or cannot start (`./StorageNote.tsx`, `./EmptyBattery.tsx`), that its telephone is off (`./OffNote.tsx`), and how it
// is held (`../closeup/TurnHint.tsx`). On a phone's window it is a line of the strip over the bar (`./NoteStrip.tsx`),
// its words over its buttons where the window is too narrow for one line. Else it is a card over the phone, centred on
// its main screen, else a third of the way down the phone. The card takes no room of the phone's, and no pointer but on
// a button of its own.

import { useContext, useEffect, useState, type ComponentProps, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";
import { laidBoxOf } from "@ngfxe/ui-kit/frame";
import { cn } from "@ngfxe/ui-kit/utils";

import { NoteStripContext } from "./NoteStrip";
import { seenScreen } from "./stageGeometry";

/** Where the note stands in the phone's box (`box`, CSS pixels from its corner). */
function noteAt(box: HTMLElement): { x: number; y: number } {
  const r = laidBoxOf(box);
  // the box's own pixels, whatever scale its motion draws it at
  const k = box.offsetWidth > 0 ? r.width / box.offsetWidth : 1;
  const lcd = laidBoxOf(seenScreen(box));
  if (lcd === undefined || k === 0) return { x: box.offsetWidth / 2, y: box.offsetHeight / 3 };
  return { x: (lcd.left - r.left + lcd.width / 2) / k, y: (lcd.top - r.top + lcd.height / 2) / k };
}

/** What a person can do about it: a button with these words, two at most. */
export interface NoteAct {
  readonly words: string;
  readonly act: () => void;
}

/** `children`: the words; `acts`: their buttons, `centred` under them in the card; `icon`: a sign of the note's own, or
 *  none (`false`). */
interface NoteProps extends Omit<ComponentProps<"div">, "children"> {
  box: RefObject<HTMLElement | null>;
  variant: ComponentProps<typeof Callout>["variant"];
  icon?: ReactNode;
  acts?: readonly NoteAct[] | undefined;
  centred?: boolean;
  children: ReactNode;
}

/** The note over the phone's box (`box`), or in the strip. */
export function StageNote({ box, variant, icon, acts = [], centred = false, children, ...props }: NoteProps) {
  const strip = useContext(NoteStripContext);
  const buttons = acts.map(({ words, act }) => (
    <Button
      key={words}
      variant="secondary"
      // in the strip a bar's button, as high as those of the bar under it: a finger has all of the strip's height
      size={strip === null ? "sm" : "bar"}
      className={strip === null ? "pointer-events-auto" : undefined}
      onClick={act}
    >
      {words}
    </Button>
  ));
  if (strip !== null)
    return createPortal(
      <div
        className={cn(
          "flex flex-wrap items-center justify-center gap-x-2 px-2 text-note",
          // as high with words alone as with buttons
          acts.length === 0 ? "py-2.5" : "py-1",
        )}
        {...props}
      >
        <span className="flex min-w-0 items-center gap-2 px-1 [&>svg]:shrink-0" role="status">
          {icon}
          {children}
        </span>
        {acts.length === 0 ? null : <span className="flex items-center gap-1">{buttons}</span>}
      </div>,
      strip,
    );
  return (
    <NoteCard box={box} {...props}>
      <Callout variant={variant} icon={icon} role={acts.length === 0 ? "status" : undefined}>
        {acts.length === 0 ? (
          children
        ) : (
          <div className={cn("flex flex-col gap-2", centred ? "items-center text-center" : "items-start")}>
            <span role="status">{children}</span>
            {buttons}
          </div>
        )}
      </Callout>
    </NoteCard>
  );
}

/** The card, over the phone's box. */
function NoteCard({ box, children, ...props }: ComponentProps<"div"> & { box: RefObject<HTMLElement | null> }) {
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
