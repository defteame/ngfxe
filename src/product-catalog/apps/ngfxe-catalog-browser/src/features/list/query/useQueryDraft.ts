// SPDX-License-Identifier: MPL-2.0
// The query box's text as it is typed. The list filters on it at once (deferred, so typing stays quick); the address
// and the sentences' search follow 200 ms after typing stops, on Enter or on leaving the box, and before any
// navigation. A query changed from outside (a chip removed, Back) replaces the draft.

import { useCallback, useEffect, useRef, useState } from "react";

import { beforeNavigate } from "../../../shared/lib/router.ts";

/** How long typing must pause before the address follows. */
export const QUERY_IDLE_MS = 200;

export interface QueryDraft {
  /** The text in the box. */
  draft: string;
  setDraft: (text: string) => void;
  /** Writes the draft to the address now, if it is not there. */
  commit: () => void;
  /** The draft as last typed, for an action that writes the list's state (outside a render). */
  latest: () => string;
}

/** The draft of `q`, the address's query; `onCommit` writes a draft to the address. */
export function useQueryDraft(q: string, onCommit: (q: string) => void): QueryDraft {
  const [draft, setDraftState] = useState(q);
  const [seen, setSeen] = useState(q);
  /** The draft last written to the address, until the address shows it. */
  const [ours, setOurs] = useState<string | null>(null);
  /** How many times the query changed from outside. */
  const [resets, setResets] = useState(0);
  if (q !== seen) {
    setSeen(q);
    if (q === ours) setOurs(null);
    else {
      setDraftState(q);
      setResets((n) => n + 1);
    }
  }
  const latest = useRef({ q, draft: q, pending: false, onCommit });
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    latest.current.q = q;
    latest.current.onCommit = onCommit;
  });
  // a draft replaced from outside is no longer written
  useEffect(() => {
    if (resets === 0) return;
    if (timer.current !== null) clearTimeout(timer.current);
    timer.current = null;
    latest.current.pending = false;
  }, [resets]);
  useEffect(() => {
    if (!latest.current.pending) latest.current.draft = draft;
  }, [draft]);

  const commit = useCallback(() => {
    if (timer.current !== null) clearTimeout(timer.current);
    timer.current = null;
    const now = latest.current;
    if (!now.pending) return;
    now.pending = false;
    if (now.draft === now.q) return;
    setOurs(now.draft);
    now.onCommit(now.draft);
  }, []);

  const setDraft = useCallback(
    (text: string) => {
      setDraftState(text);
      latest.current.draft = text;
      latest.current.pending = true;
      if (timer.current !== null) clearTimeout(timer.current);
      timer.current = setTimeout(commit, QUERY_IDLE_MS);
    },
    [commit],
  );

  useEffect(() => beforeNavigate(commit), [commit]);
  useEffect(
    () => () => {
      if (timer.current !== null) clearTimeout(timer.current);
    },
    [],
  );

  return { draft, setDraft, commit, latest: useCallback(() => latest.current.draft, []) };
}
