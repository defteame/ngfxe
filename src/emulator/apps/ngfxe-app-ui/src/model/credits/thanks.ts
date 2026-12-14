// SPDX-License-Identifier: MPL-2.0
// The README's acknowledgements as *Credits and notices* thanks them (`@ngfxe/core/thanks.json`, written by
// `cargo xtask gen thanks` from the README's tables): a group for each table, its note (the README's words before the
// table) and each source its words with their links.

import thanks from "@ngfxe/core/thanks.json" with { type: "json" };

/** A piece of a source's words: their text, and the address they link to where they are a link. */
export interface ThanksPiece {
  readonly text: string;
  readonly href?: string;
}

/** A table of the acknowledgements: its heading, the README's words before it (none where it has none), and each
 *  source's words. */
export interface ThanksGroup {
  readonly title: string;
  readonly note?: readonly ThanksPiece[];
  readonly sources: readonly (readonly ThanksPiece[])[];
}

/** The groups, in the README's order. */
export const THANKS: readonly ThanksGroup[] = thanks.groups;
