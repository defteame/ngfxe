// SPDX-License-Identifier: MPL-2.0
// The key map's errors as the editor lists them: the core's words, a line each, with a parenthesised list at an error's
// end (the phone's keys, the PC key names, the window commands) given with its first error alone.

/** Each error's line, without a parenthesised end an earlier error already gave. */
export function verdictLines(errors: readonly string[]): string[] {
  const said = new Set<string>();
  return errors.map((e) => {
    const m = /^(.*\S) (\([^()]*\))$/.exec(e);
    if (!m) return e;
    const [, head = e, tail = ""] = m;
    if (said.has(tail)) return head;
    said.add(tail);
    return e;
  });
}
