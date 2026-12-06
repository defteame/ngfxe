// SPDX-License-Identifier: MPL-2.0
// What the editor says: its live region's words — what was done, the selection's change, a refusal —
// and, for a refusal, the same words in the hint line for a moment, so that nothing the editor refuses is silent
// (`./HintLine.tsx`). One voice an editing session, kept beside it (not in its document, nor in its draft): the canvas
// says what its gestures did, a row of the checklist the selection it made, the keys what they refused, every undo and
// redo the step it took back or made again (`undoSaid`, `redoSaid`). Each saying is counted (`n`), so the same words
// said again are shown again.

import { useStore } from "zustand";
import { createStore, type StoreApi } from "zustand/vanilla";

import { redoable, undoable } from "../../model/skin-edit/history";
import { useSessionStore, type Session } from "./session";

/** The voice's state: the live region's words, and a refusal shown in the hint line (null: none now). */
export interface Voice {
  readonly said: { readonly words: string; readonly n: number };
  readonly notice: { readonly words: string; readonly n: number } | null;
}

const voices = new WeakMap<Session, StoreApi<Voice>>();

/** The voice of the session `s` (made the first time it is asked for). */
export function voiceOf(s: Session): StoreApi<Voice> {
  let v = voices.get(s);
  if (v === undefined) {
    v = createStore<Voice>(() => ({ said: { words: "", n: 0 }, notice: null }));
    voices.set(s, v);
  }
  return v;
}

/** `words` said in the live region. */
export function say(s: Session, words: string): void {
  const v = voiceOf(s);
  v.setState({ said: { words, n: v.getState().said.n + 1 } });
}

/** A refusal: `words` said in the live region and shown in the hint line. */
export function refuse(s: Session, words: string): void {
  const v = voiceOf(s);
  const n = v.getState().said.n + 1;
  v.setState({ said: { words, n }, notice: { words, n } });
}

/** The refusal in the hint line let go: what it was about (a drawing, a gesture) has ended. */
export function quiet(s: Session): void {
  const v = voiceOf(s);
  if (v.getState().notice !== null) v.setState({ notice: null });
}

/** Undo, said: the step taken back, in its words ("Undone: move key 4"); nothing to undo, said so. */
export function undoSaid(s: Session): void {
  const st = s.getState();
  const step = undoable(st.history);
  if (step === undefined) {
    say(s, "Nothing to undo");
    return;
  }
  st.undo();
  // the hint a step left (an offer to undo it, a shape placed) no longer stands
  st.setHint(null);
  say(s, `Undone: ${step.label}`);
}

/** Redo, said: the step made again, in its words ("Redone: move key 4"); nothing to redo, said so. */
export function redoSaid(s: Session): void {
  const st = s.getState();
  const step = redoable(st.history);
  if (step === undefined) {
    say(s, "Nothing to redo");
    return;
  }
  st.redo();
  // the hint a step left (an offer to undo it, a shape placed) no longer stands
  st.setHint(null);
  say(s, `Redone: ${step.label}`);
}

/** The session's voice, read in a render. */
export function useVoice<T>(selector: (v: Voice) => T): T {
  return useStore(voiceOf(useSessionStore()), selector);
}
