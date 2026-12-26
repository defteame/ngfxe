// SPDX-License-Identifier: MPL-2.0
// Where the keyboard goes with a place of the browser: the row that opened it goes with its list. A place opened has the
// keyboard on its first row, the one gone back to on the row one came from; one with no row to stand on (its list still
// being read, a conversation) on the way back.

import { useLayoutEffect, useRef, type RefObject } from "react";

import { up, type Place } from "../../model/files/listing";
import { useFocusLost } from "../../shared/lib/useFocusLost";

/** A row that opens what it names: a kind's, a folder's or file's, a person's or conversation's, the templates'. */
const ROWS = "[data-files-kind], [data-row], [data-personal] li > button, [data-templates]";

/** `box`: the browser's own element; `place`: the one shown. After `useOwnScroll`, whose place it leaves alone. */
export function useOwnFocus(box: RefObject<HTMLElement | null>, place: Place): void {
  const at = JSON.stringify(place);
  const lost = useFocusLost(box);
  const was = useRef<{ place: Place; rows: Map<string, number> }>({ place, rows: new Map() });
  useLayoutEffect(() => {
    const own = box.current;
    if (!own) return;
    const { rows, place: from } = was.current;
    was.current.place = JSON.parse(at) as Place;
    if (at !== JSON.stringify(from) && lost() !== null) {
      const back = JSON.stringify(up(from)) === at;
      const there = own.querySelectorAll<HTMLElement>(ROWS);
      const to = there[back ? (rows.get(at) ?? 0) : 0] ?? own.querySelector<HTMLElement>("[data-files-back]");
      to?.focus({ preventScroll: true });
    }
    const keep = (e: FocusEvent) => {
      const row = e.target instanceof Element ? e.target.closest(ROWS) : null;
      if (row !== null) rows.set(at, [...own.querySelectorAll(ROWS)].indexOf(row));
    };
    own.addEventListener("focusin", keep);
    return () => {
      own.removeEventListener("focusin", keep);
    };
  }, [box, at, lost]);
}
