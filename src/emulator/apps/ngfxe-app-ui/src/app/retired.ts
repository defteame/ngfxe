// SPDX-License-Identifier: MPL-2.0
// Configuration links are retired: nothing of the person's goes to a server. An old link (`/c/{token}`) reaches the app
// as `/?notice=link-retired`, the server's redirect, or as `/c/…` itself from an older server; the app says so once, at
// the top of Home.

/** What a retired configuration link's page says, once: what happened, and the next step. */
export const RETIRED = "This configuration link no longer works. Make the phone instance again under Start new.";

/** Whether the page was opened from a retired configuration link: `?notice=link-retired`, or a path below `/c/`. */
export function fromRetiredLink(path: string, search: string): boolean {
  return /^\/c(\/|$)/.test(path) || new URLSearchParams(search).get("notice") === "link-retired";
}
