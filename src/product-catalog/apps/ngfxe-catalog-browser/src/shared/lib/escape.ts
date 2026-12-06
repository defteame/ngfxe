// SPDX-License-Identifier: MPL-2.0
// What Escape closes when no overlay has it: a part registers its close while it is open (`useCloseOnEscape`), and the
// page's key listener (`app/keys.ts`) runs the one registered last.

import { useEffect, useRef } from "react";

const closes: (() => void)[] = [];

/** Runs the close registered last; whether there was one. */
export function closeLatest(): boolean {
  const close = closes.at(-1);
  close?.();
  return close !== undefined;
}

/** While `close` is given, Escape runs it. */
export function useCloseOnEscape(close: (() => void) | null): void {
  const latest = useRef(close);
  useEffect(() => {
    latest.current = close;
  });
  const on = close !== null;
  useEffect(() => {
    if (!on) return undefined;
    const run = () => latest.current?.();
    closes.push(run);
    return () => {
      closes.splice(closes.indexOf(run), 1);
    };
  }, [on]);
}
