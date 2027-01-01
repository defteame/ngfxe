// SPDX-License-Identifier: MPL-2.0
// The way back of a page that has something to do as it is left (the skin editor keeps a change as a draft), for what
// leaves it from outside: Android's Back (`../app/back.ts`).

import { useEffect } from "react";

let way: (() => void) | null = null;

/** The way back of the page shown, if it has one of its own. */
export function wayBack(): (() => void) | null {
  return way;
}

/** `go` is this page's way back while it is shown. */
export function useWayBack(go: () => void): void {
  useEffect(() => {
    way = go;
    return () => {
      if (way === go) way = null;
    };
  }, [go]);
}
