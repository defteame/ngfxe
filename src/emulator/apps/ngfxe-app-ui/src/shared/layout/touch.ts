// SPDX-License-Identifier: MPL-2.0
// Whether the person works the page by touch: its primary pointer is coarse (a phone's, a tablet's: `(pointer:
// coarse)`), or the last press that gave the page activation was a finger's. Words say "tap" there, and "click or press
// a key" elsewhere.

import { useEffect, useState } from "react";

import { useShellLayout } from "./ShellProvider";

/** The person works the page by touch, kept current. */
export function useTouch(): boolean {
  const { coarse } = useShellLayout();
  const [touched, setTouched] = useState(false);
  useEffect(() => {
    const press = (e: Event) => {
      const type = (e as { pointerType?: unknown }).pointerType;
      setTouched(e.type === "touchend" || type === "touch");
    };
    const key = () => {
      setTouched(false);
    };
    for (const kind of ["pointerup", "touchend"]) window.addEventListener(kind, press, true);
    window.addEventListener("keydown", key, true);
    return () => {
      for (const kind of ["pointerup", "touchend"]) window.removeEventListener(kind, press, true);
      window.removeEventListener("keydown", key, true);
    };
  }, []);
  return coarse || touched;
}
