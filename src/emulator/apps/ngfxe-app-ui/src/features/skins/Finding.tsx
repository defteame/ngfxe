// SPDX-License-Identifier: MPL-2.0
// A check's finding as the page shows it: a sentence (its first letter a capital, unless it starts with code), a
// title's " -- " the page's dash, code between backticks in the code's face.

import { CodeWords } from "@ngfxe/ui-kit/components/code-words";

import { dashes } from "../../shared/lib/text";

/** `words` as a sentence: its first letter a capital, unless they start with code. */
export function sentence(words: string): string {
  return words.startsWith("`") ? words : words.charAt(0).toUpperCase() + words.slice(1);
}

/** Why a skin this version cannot use is so: its first finding (`ngfxe_app_shell::skinedit`'s, the reader's words). */
export function cantUseWhy(findings: readonly string[]): string {
  return findings[0] ?? "";
}

export function Finding({ words }: { words: string }) {
  return <CodeWords>{sentence(dashes(words))}</CodeWords>;
}
