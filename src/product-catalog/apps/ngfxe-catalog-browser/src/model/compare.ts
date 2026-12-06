// SPDX-License-Identifier: MPL-2.0
// The compare set's logic, apart from its storage (`store/prefs.ts`) and its page (`features/compare/Compare.tsx`).

/** The most product types the compare page shows side by side. */
export const COMPARE_MAX = 5;

/** The set with `id` toggled. A new one goes last; past the maximum, the first drops out. */
export function toggled(ids: readonly string[], id: string): string[] {
  return ids.includes(id) ? ids.filter((x) => x !== id) : [...ids, id].slice(-COMPARE_MAX);
}

/** The list with the item at `from` moved to `to` (clamped to the list); the others keep their order. */
export function moved<T>(list: readonly T[], from: number, to: number): T[] {
  const out = [...list];
  if (from < 0 || from >= out.length) return out;
  const [item] = out.splice(from, 1);
  if (item === undefined) return [...list];
  out.splice(Math.max(0, Math.min(out.length, to)), 0, item);
  return out;
}

/** The list with `id` moved one place earlier (`by` -1) or later (1); at either end, unchanged. */
export function stepped(ids: readonly string[], id: string, by: -1 | 1): string[] {
  const at = ids.indexOf(id);
  return at < 0 || at + by < 0 || at + by >= ids.length ? [...ids] : moved(ids, at, at + by);
}

/** Whether two lists hold the same names, whatever their order. */
export function sameMembers(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((x) => b.includes(x));
}

/** What a compare page shows after the set changed from `before` to `after` (in any tab): the new set if the page
 *  showed the old set's names, in any order; else null (a page opened on other names stays). */
export function followed(
  shown: readonly string[],
  before: readonly string[],
  after: readonly string[],
): string[] | null {
  if (before.length === after.length && before.every((x, i) => after[i] === x)) return null;
  if (!sameMembers(shown, before)) return null;
  return [...after];
}
