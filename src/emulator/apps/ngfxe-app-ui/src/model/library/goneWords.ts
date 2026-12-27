// SPDX-License-Identifier: MPL-2.0
// What Home says of the phones whose files the browser deleted (`../../store/gonePhones.ts`).

import { namesWords } from "./importWords";

/** How many phones are named; the rest are counted. */
const NAMED = 3;

export function goneWords(names: readonly string[]): string {
  const more = names.length - NAMED;
  const said = more > 0 ? [...names.slice(0, NAMED), `${String(more)} more`] : names;
  return (
    `The browser deleted the files of ${namesWords(said)}. It does that when the disk is full. ` +
    "A phone you exported can be imported again."
  );
}
