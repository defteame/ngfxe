// SPDX-License-Identifier: MPL-2.0
// A menu's title under a finger (`./tap.ts`'s rule for a control that acts once). Radix opens a menu on pointer down,
// a finger's touch included, so a finger starting to scroll a list across a row's menu opened it. Here a finger's
// down is kept from Radix (the browser may yet take the gesture for a scroll) and the title opens or closes its menu on
// the finger's tap. Mouse and keyboard stay Radix's.

import { useRef, useState, type MouseEvent, type PointerEvent } from "react";

import { byFinger, FingerTap } from "./tap";

type On<E> = ((e: E) => void) | undefined;

/** A menu title's own handlers (kept: each runs first). */
interface TitleHandlers {
  onPointerDown?: On<PointerEvent<HTMLButtonElement>>;
  onPointerEnter?: On<PointerEvent<HTMLButtonElement>>;
  onPointerMove?: On<PointerEvent<HTMLButtonElement>>;
  onPointerUp?: On<PointerEvent<HTMLButtonElement>>;
  onPointerCancel?: On<PointerEvent<HTMLButtonElement>>;
  onClick?: On<MouseEvent<HTMLButtonElement>>;
}

/** A menu title's handlers: a finger's tap opens the menu if it was closed at the touch, and closes it if it was open
 *  (`setOpen`; `open`, whether it is open now; the touch itself may already have closed it, as a touch outside does).
 *  A finger's down and enter are kept from Radix, which opens on them; the rest are `own`'s. */
export function useFingerOpens(
  open: boolean,
  setOpen: (open: boolean) => void,
  own: TitleHandlers,
): Required<TitleHandlers> {
  const [tap] = useState(() => new FingerTap());
  // whether the menu was open at the finger's touch
  const wasOpen = useRef(false);
  return {
    onPointerDown(e) {
      own.onPointerDown?.(e);
      tap.down(e);
      wasOpen.current = open;
      // Radix's handler runs only where this one did not prevent it
      if (!e.defaultPrevented && byFinger(e)) e.preventDefault();
    },
    onPointerEnter(e) {
      own.onPointerEnter?.(e);
      // a menu bar opens the title a pointer enters while one of its menus is open: not at a finger's touch
      if (!e.defaultPrevented && byFinger(e)) e.preventDefault();
    },
    onPointerMove(e) {
      own.onPointerMove?.(e);
      tap.move(e);
    },
    onPointerUp(e) {
      own.onPointerUp?.(e);
      tap.up(e);
    },
    onPointerCancel(e) {
      own.onPointerCancel?.(e);
      tap.cancel(e);
    },
    onClick(e) {
      own.onClick?.(e);
      if (!tap.fingered()) return;
      if (tap.tapped() && !e.defaultPrevented) setOpen(!wasOpen.current);
    },
  };
}
