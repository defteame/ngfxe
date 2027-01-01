// SPDX-License-Identifier: MPL-2.0
// What the page says of the phone on its stage, a line of the strip at the stage's foot (`./NoteStrip.tsx`): what it
// waits for while it is off for its memory card (`./CardOff.tsx`) or cannot start (`./StorageNote.tsx`,
// `./EmptyBattery.tsx`), that it or its telephone is off (`./OffNote.tsx`), what it wants of this device or its person
// (`./MediaNote.tsx`), that its changes wait for a restart (`./RestartNote.tsx`), and how its sound comes
// back (`./SoundNote.tsx`). Its words stand over its buttons where the stage is too narrow for one line.

import { useContext, useRef, type ComponentProps, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { Button } from "@ngfxe/ui-kit/components/button";
import { byNoPointer } from "@ngfxe/ui-kit/tap";

import { NoteStripContext, type NoteRank } from "./NoteStrip";

/** What a person can do about it: a button with these words, two at most. */
export interface NoteAct {
  readonly words: string;
  readonly act: () => void;
}

/** Its button, a bar's, as high as those of the bar under it: a finger has all of the strip's height. A note can come up
 *  under the finger that holds the phone's power key: a press that began before the button was there is none of it. */
function ActButton({ words, act }: NoteAct) {
  const began = useRef(false);
  return (
    <Button
      variant="secondary"
      size="bar"
      onPointerDown={() => {
        began.current = true;
      }}
      onClick={(e) => {
        // the keyboard's press is a click alone
        const own = began.current || byNoPointer(e);
        began.current = false;
        if (own) act();
      }}
    >
      {words}
    </Button>
  );
}

/** `children`: the words, a refusal's (`alert`) read out at once; `acts`: their buttons, or `control`, one of its own;
 *  `icon`: a sign before them; `rank`: which of several is seen (`./NoteStrip.module.css`); `room`: what the phone
 *  gives it less than all of its room (`./NoteStrip.tsx`'s `NoteRoom`). */
interface NoteProps extends Omit<ComponentProps<"div">, "children"> {
  rank?: NoteRank;
  room?: "clear" | "none";
  alert?: boolean;
  icon?: ReactNode;
  acts?: readonly NoteAct[] | undefined;
  control?: ReactNode;
  children: ReactNode;
}

export function StageNote({
  rank = "phone",
  room,
  alert = false,
  icon,
  acts = [],
  control,
  children,
  ...props
}: NoteProps) {
  const strip = useContext(NoteStripContext);
  if (strip === null) return null;
  return createPortal(
    <div
      // as high with words alone as with a bar's buttons
      className="flex min-h-[calc(var(--spacing-control-sm)+0.25rem)] flex-wrap items-center justify-center gap-x-2 px-2 py-1 text-note"
      data-rank={rank}
      data-gives={room}
      // nothing of it is the phone's: React hands its presses to the stage it is written in, past the strip it lies in
      onPointerDown={(e) => {
        e.stopPropagation();
      }}
      {...props}
    >
      <span
        className="flex min-h-[calc(var(--spacing-icon)+0.75rem)] min-w-0 items-center gap-2 px-1 [&>svg]:shrink-0"
        role={alert ? "alert" : "status"}
      >
        {icon}
        {children}
      </span>
      {control}
      {acts.length === 0 ? null : (
        <span className="flex items-center gap-1">
          {acts.map((a) => (
            <ActButton key={a.words} {...a} />
          ))}
        </span>
      )}
    </div>,
    strip,
  );
}
