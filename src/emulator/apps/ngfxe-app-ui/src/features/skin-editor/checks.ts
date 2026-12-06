// SPDX-License-Identifier: MPL-2.0
// The editor's live checks: the core checks the document (`Core.skinCheck`, through the store's `checkSkin`) as the
// editor opens it and once its changes rest for a moment, never during a press of the canvas (a drag held still is no
// change at rest: the check waits for its release). Each answer is kept for the document it checked; an answer for a
// document no longer shown is dropped. And the check in words: the top row's count, and the line heading the findings'
// drawer that is also the count's tooltip.

import { useEffect, useRef } from "react";

import type { SkinChecked } from "@ngfxe/core";

import type { SkinDoc } from "../../model/skin-edit/document";
import { errorText } from "../../shared/lib/text";
import { useAppStore } from "../../store/context";
import { docNow, useSession, useSessionStore } from "./session";

/** How long the document rests after a change before the core checks it, milliseconds. */
export const CHECK_AFTER_MS = 300;

/** The document checked by the core as the editor opens it and after each change has rested, no press of the canvas
 *  under way. */
export function useLiveCheck(): void {
  const store = useAppStore();
  const session = useSessionStore();
  const doc = useSession(docNow);
  const pressed = useSession((s) => s.gesture);
  const first = useRef(true);
  // the document last asked about: a press let go that changed nothing asks nothing again
  const asked = useRef<SkinDoc | null>(null);
  useEffect(() => {
    if (pressed || asked.current === doc) return;
    const ask = () => {
      asked.current = doc;
      // an answer for the document shown: a later change's own check answers for the later one
      const shown = () => docNow(session.getState()) === doc;
      store
        .getState()
        .checkSkin(JSON.stringify(doc.manifest))
        .then(
          (result) => {
            if (shown()) session.getState().setChecked(doc, result);
          },
          (e: unknown) => {
            if (shown()) session.getState().setCheckFailed(errorText(e));
          },
        );
    };
    const wait = first.current ? 0 : CHECK_AFTER_MS;
    first.current = false;
    const t = setTimeout(ask, wait);
    return () => {
      clearTimeout(t);
    };
  }, [store, session, doc, pressed]);
}

/** The errors of a check (the package is refused for one). */
export function errorsOf(c: SkinChecked): number {
  return c.findings.filter((f) => f.error).length;
}

/** The check in a few words, as the top row says it: none yet, not run (`failed`), or its errors' count. */
export function countWords(c: SkinChecked | null, failed: string | null): string {
  if (failed !== null) return "Not checked";
  if (c === null) return "Checking…";
  const n = errorsOf(c);
  return n === 0 ? "All checks pass" : `${String(n)} to fix`;
}

/** The check in a line, as the findings' drawer heads it and the top row's count says it in its tooltip: its errors
 *  and its notes counted. */
export function lineWords(c: SkinChecked | null, failed: string | null): string {
  if (failed !== null) return `Not checked: ${failed}`;
  if (c === null) return "Checking the skin…";
  const errors = errorsOf(c);
  const notes = c.findings.length - errors;
  const parts = [
    errors === 0 ? "All checks pass" : `${String(errors)} to fix`,
    notes === 0 ? null : notes === 1 ? "1 note" : `${String(notes)} notes`,
  ];
  return parts.filter((p) => p !== null).join(", ");
}
