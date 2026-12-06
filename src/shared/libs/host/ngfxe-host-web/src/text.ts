// SPDX-License-Identifier: MPL-2.0
// A thrown value as text or as an `Error`, for every page and client.

/** What was thrown: an `Error`'s message, else the value as text. */
export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** What was thrown as an `Error`: itself, or one whose message is the value as text. */
export function asError(e: unknown): Error {
  return e instanceof Error ? e : new Error(String(e));
}

/** A refusal of text that did not parse as JSON: `<what> is not JSON: <the parser's words>`. */
export function notJson(what: string, e: unknown): string {
  return `${what} is not JSON: ${errorText(e)}`;
}
