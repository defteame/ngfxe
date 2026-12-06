// SPDX-License-Identifier: MPL-2.0
// A field of the properties typed into: its words kept as typed while they are typed, and why they do
// not read said under them; taken as a whole on Enter and when the field is left, each taking one step of the history
// (a value the document refuses said there, and not taken); left with words it does not take, the value is put back
// and why is said where the editor speaks (`left`); Escape puts the value back, and goes no further. A field
// of several lines takes Shift+Enter as a new line. Every field of the properties is one (`./Properties.tsx`,
// `./PointFields.tsx`, `./PackageDetails.tsx`, `./NumberField.tsx`), so that each applies the same way.

import { useState, type KeyboardEvent } from "react";

/** A field's words read: the value they give, or why they give none. */
export type Read<V> = (t: string) => { readonly value: V } | { readonly error: string };

/** What a field typed into needs: the value shown (the document's), how its words read, how a value is taken (null, or
 *  the document's refusal in words) and the end of its step. */
export interface Typed<V> {
  readonly value: string;
  readonly read: Read<V>;
  readonly take: (v: V) => string | null;
  readonly end: () => void;
  /** A field of several lines: Shift+Enter a new line. */
  readonly lines?: boolean;
  /** Why the words do not read said only when they are taken (a text a person types a while, as JSON), not as typed. */
  readonly quiet?: boolean;
  /** The field left with words it does not take (`words`: why): said, as the value is put back. */
  readonly left?: (words: string) => void;
}

/** A field's state and its handlers: the words shown, why they are not taken, and its events. */
export interface TypedField {
  readonly value: string;
  readonly error: string | null;
  readonly onChange: (e: { readonly target: { readonly value: string } }) => void;
  readonly onKeyDown: (e: KeyboardEvent<HTMLElement>) => void;
  readonly onBlur: () => void;
  /** Words taken at once, as if typed and entered (a number field's arrows). */
  readonly put: (text: string) => void;
}

export function useTyped<V>(p: Typed<V>): TypedField {
  const [draft, setDraft] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const putBack = () => {
    setDraft(null);
    setError(null);
  };
  /** The words `text` taken, a step: null where they are, or where they are the value already; else why not. */
  const takeText = (text: string): string | null => {
    if (text === p.value) {
      putBack();
      return null;
    }
    const r = p.read(text);
    if ("error" in r) {
      setError(r.error);
      return r.error;
    }
    const refused = p.take(r.value);
    if (refused !== null) {
      setError(refused);
      return refused;
    }
    putBack();
    p.end();
    return null;
  };
  /** The words typed taken (`takeText`); nothing where none are typed. */
  const commit = (): string | null => (draft === null ? null : takeText(draft));
  return {
    value: draft ?? p.value,
    error,
    onChange: (e) => {
      const t = e.target.value;
      setDraft(t);
      const r = p.quiet === true ? null : p.read(t);
      setError(r !== null && "error" in r ? r.error : null);
    },
    onKeyDown: (e) => {
      if (e.nativeEvent.isComposing) return;
      if (e.key === "Enter" && !(p.lines === true && e.shiftKey)) {
        e.preventDefault();
        commit();
      } else if (e.key === "Escape" && draft !== null) {
        e.preventDefault();
        e.stopPropagation();
        putBack();
      }
    },
    // left: taken, else the value put back, and why said where the editor speaks (the words under the field go
    // with them)
    onBlur: () => {
      const why = commit();
      if (why === null) return;
      putBack();
      p.left?.(why);
    },
    put: (text) => {
      takeText(text);
    },
  };
}
