// SPDX-License-Identifier: MPL-2.0
// Whether the status bar says that a phone's keyboard is worked with the computer's: in the hint's own place while
// nothing else is said there, from the first time in this browser that a person reaches a phone's keyboard on a
// computer until they type on it, look at the Keyboard section or shut the phone.

import { useEffect, useRef } from "react";

import { routeFor } from "../../../model/input/keyRoute";
import { phoneHasLetters } from "../../../model/input/shortcuts";
import { typeWords, type TypeWords } from "../../../model/input/typeWords";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../../store/context";
import { menuShown, type PhoneSession } from "../../../store/store";

/** What of `UiSlice.used` it is kept as. */
const TYPED = "typed";

/** The words, or null: nothing to be said. */
export function useTypeHint(phone: PhoneSession | null): TypeWords | null {
  const store = useAppStore();
  const { fingerOnly } = useShellLayout();
  const told = useApp((s) => s.used[TYPED] === true);
  const listed = useApp((s) => menuShown(s.menu) && s.menu.section === "keyboard");
  const bindings = useApp((s) => s.keymap?.bindings);
  const said = phone !== null && phoneHasLetters({ phone }) && !fingerOnly && !told && !listed;
  const was = useRef(false);
  useEffect(() => {
    if (was.current && !said) store.getState().noteUsed(TYPED);
    was.current = said;
    if (!said) return;
    const typed = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || routeFor(document.activeElement) !== "phone") return;
      if (e.key.length === 1 || /^F[1-4]$/.test(e.key)) store.getState().noteUsed(TYPED);
    };
    window.addEventListener("keydown", typed, true);
    return () => {
      window.removeEventListener("keydown", typed, true);
    };
  }, [store, said]);
  return said ? typeWords(phone.face, bindings ?? {}) : null;
}
