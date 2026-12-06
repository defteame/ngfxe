// SPDX-License-Identifier: MPL-2.0
// One owner per phone across this browser's tabs (the core's lock, `ngfxe-app-driver`'s `web/owner.rs`: a Web Lock per
// phone folder). Before Start the page asks whether a phone's lock is held (another tab runs it), and takes it over
// when the person says so (Web Locks' `steal`: the other tab's phone stops, nothing more of it is written, and this
// page's core gets the lock). A browser without Web Locks has no lock to ask about.

/** The part of `navigator.locks` the page uses. */
export interface Locks {
  query(): Promise<{ held?: { name?: string }[] }>;
  request(name: string, options: { steal?: boolean }, callback: () => unknown): Promise<unknown>;
}

/** This browser's `navigator.locks`, where it has them. */
export function browserLocks(): Locks | null {
  const nav = (globalThis as { navigator?: { locks?: Locks } }).navigator;
  return nav?.locks ?? null;
}

/** The core's lock of the phone a card's key names (`phone:<folder>` → `ngfxe-phone:phones/<folder>`); `null` for an
 *  image's key, whose folder the page does not know (the core asks for it at power-on, and says when it is held). */
export function lockOfKey(key: string): string | null {
  return key.startsWith("phone:") ? `ngfxe-phone:phones/${key.slice("phone:".length)}` : null;
}

/** Whether another context holds the lock `name` now. */
export async function heldElsewhere(name: string, locks: Locks | null = browserLocks()): Promise<boolean> {
  if (locks === null) return false;
  const now = await locks.query();
  return (now.held ?? []).some((l) => l.name === name);
}

/** Takes the lock `name` from whoever holds it and lets it go at once: its holder's phone stops, and the core's own
 *  request gets it next. */
export async function takeOver(name: string, locks: Locks | null = browserLocks()): Promise<void> {
  if (locks === null) return;
  await locks.request(name, { steal: true }, () => undefined);
}

/** Whether the lock `name` is let go within `ms` (asked every `every` ms; an ended tab lets it go a moment later);
 *  `false` early once `stop()` says so. */
export async function freeWithin(
  name: string,
  ms: number,
  stop: () => boolean,
  locks: Locks | null = browserLocks(),
  every = 500,
): Promise<boolean> {
  const until = Date.now() + ms;
  for (;;) {
    if (stop()) return false;
    if (!(await heldElsewhere(name, locks))) return true;
    if (Date.now() >= until) return false;
    await new Promise((ok) => setTimeout(ok, every));
  }
}
