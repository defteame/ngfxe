// SPDX-License-Identifier: MPL-2.0
// A model's type designator kept on one line where a message names it (`RH-12`, `NHL-4JX`): a browser may break a line
// after a hyphen, which leaves `(RH-` at one line's end and `12)` at the next one's start. A hardware revision the same
// (`HWID 0720`, never `HWID` at one line's end and `0720` at the next one's start), and words that read as one (`left
// out`, never `left` at one line's end and `out` at the next one's start; `to-do`). The words stay as they are written
// (no no-break hyphen or space: what a person copies is what they read); each is wrapped in a span that does not wrap.
// Every surface that shows a message's words (a toast, a status line, a page's notes) or a model's revisions draws them
// through `keepDesignators`.

import type { ReactNode } from "react";

/** A type designator as a message names one: two to four capitals, a hyphen, a digit and up to four more digits or
 *  capitals (`RH-12`, `RM-37`, `NPL-5`, `NHL-4JX`); and a hardware revision (`HWID 0720`). Or words that read as one
 *  (`left out`, `to-do`). */
const KEPT = /\b(?:(?<designator>[A-Z]{2,4}-\d[0-9A-Z]{0,4}|HWID \d{4})|left out|to-dos?)\b/g;

/** `text` with each designator and revision in it in a span that does not wrap (`data-designator`), and each run of
 *  words that read as one (`data-kept`); the text alone where it has none. */
export function keepDesignators(text: string): ReactNode {
  const parts: ReactNode[] = [];
  let at = 0;
  for (const m of text.matchAll(KEPT)) {
    if (m.index > at) parts.push(text.slice(at, m.index));
    const mark = m.groups?.designator === undefined ? { "data-kept": "" } : { "data-designator": "" };
    parts.push(
      <span key={m.index} className="whitespace-nowrap" {...mark}>
        {m[0]}
      </span>,
    );
    at = m.index + m[0].length;
  }
  if (parts.length === 0) return text;
  if (at < text.length) parts.push(text.slice(at));
  return parts;
}
