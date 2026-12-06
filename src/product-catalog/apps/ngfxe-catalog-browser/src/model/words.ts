// SPDX-License-Identifier: MPL-2.0
// Wording: a count with its noun, a verb that agrees with a count, and a field's description as a line on screen.

/** A count and its noun, plural unless the count is one: `1 product type`, `12 product types`. */
export function count(n: number, one: string, many = `${one}s`): string {
  return `${n.toLocaleString("en")} ${n === 1 ? one : many}`;
}

/** The words that agree with a count: `one` for one, `many` for any other (`1 shows`, `3 show`). */
export function agree(n: number, one: string, many: string): string {
  return n === 1 ? one : many;
}

/** A field's description as a line on screen: its Markdown links and code marks dropped, its first letter a capital
 *  unless it starts with a name in code (`spec.line`). */
export function plainDoc(doc: string): string {
  const text = doc.trim();
  const s = text
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replaceAll("`", "")
    .trim();
  return text.startsWith("`") ? s : s.charAt(0).toUpperCase() + s.slice(1);
}
