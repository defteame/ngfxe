// SPDX-License-Identifier: MPL-2.0
// What a window shows while it closes. A page writes a window's words from what it is about (the phone to rename, how
// many sounds to delete), and has none of that once the window is closed, while the window still moves out: it would
// say "Rename", "0 sounds" or nothing on its way, and change its height. So a dialog, a confirmation and a sheet show
// what they last showed open until they are gone: the same elements in the same place, so nothing is drawn or read out
// anew. They take no press meanwhile, since a second one would answer the question twice.
//
// A window opened again while it still closes is a new one: the new words at once, the focus where an opening window
// puts it, and nothing left of the one before. A sheet from the page's foot turns round where it is, with the new words.
//
// Only a window its page opens and closes (`open`) does this. One with its own trigger keeps its words anyway.

import {
  createContext,
  createElement,
  useContext,
  useState,
  type ComponentType,
  type ReactElement,
  type ReactNode,
  type SyntheticEvent,
} from "react";

/** Whether the window around is open, as its page says; undefined where the page leaves that to the window. */
export const Open = createContext<boolean | undefined>(undefined);

/** A window's root (Radix's `Root`) that also tells the window's content whether it is open. */
export function tellsOpen<P extends { open?: boolean | undefined }>(Root: ComponentType<P>) {
  return function WindowRoot(props: P): ReactElement {
    return createElement(Open.Provider, { value: props.open }, createElement(Root, props));
  };
}

function stop(e: SyntheticEvent): void {
  e.preventDefault();
  e.stopPropagation();
}

/** A closing window's: no click (a key's on a button is one too) and no form sent. */
const NO_PRESS = { onClickCapture: stop, onSubmitCapture: stop };

/** A closing dialog's and confirmation's look: the browser moves it out as one finished picture (`one-picture`,
 *  `styles.css`). It is as full as it was open, and drawn anew at every step it would go later than an empty one did.
 *  Not a sheet's: it goes as quickly without, and its letters would lose their coloured edges in Chrome on the way. */
export const CLOSING = "data-[state=closed]:one-picture";

/** What a window's content shows of its `children`: `shown`, the children, or while it closes those it last had open;
 *  `presses`, its element's props while it takes no press; `opening`, another each time it opens: the key of the window
 *  with its scrim, since a window put on the page before its scrim would stand under it. */
export function useShown(children: ReactNode): {
  shown: ReactNode;
  opening: number;
  presses: Partial<typeof NO_PRESS>;
} {
  const open = useContext(Open);
  const closed = open === false;
  const [last, setLast] = useState({ closed, shown: children, opening: 0 });
  const now = {
    closed,
    shown: closed ? last.shown : children,
    opening: last.closed && !closed ? last.opening + 1 : last.opening,
  };
  if (now.closed !== last.closed || !Object.is(now.shown, last.shown)) setLast(now);
  return { shown: now.shown, opening: now.opening, presses: closed ? NO_PRESS : {} };
}
