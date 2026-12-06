// SPDX-License-Identifier: MPL-2.0
// A session that ended without its page's goodbye. Each beat keeps the session's id, the beat, when it was taken and
// whether the page was shown, in this browser's storage (`ngfxe.diag.live`); a clean `pagehide` takes it away. The next
// load finds it only where the page went without a `pagehide` (the browser's process ended under it: an iPhone's WebKit
// over its memory, Chrome on iOS's *Can't open this page*, a crash, a killed page) and reports it once (`unclean`): the
// session, its last beat, and how long before this load that beat was taken. A last beat taken while the page was
// hidden means the page may have been put away in the background, not ended in front of the person.

/** The storage's key. */
export const LIVE_KEY = "ngfxe.diag.live";

/** What a beat keeps. */
export interface Live {
  session: string;
  /** When the beat was taken, ms since 1970. */
  at: number;
  visible: boolean;
  beat: Record<string, unknown>;
}

/** The storage the mark is kept in (the page's `localStorage`, or a test's). */
export interface Keep {
  getItem(k: string): string | null;
  setItem(k: string, v: string): void;
  removeItem(k: string): void;
}

/** Keeps the session's latest beat (a storage that refuses only means no report). */
export function mark(keep: Keep | null, live: Live): void {
  try {
    keep?.setItem(LIVE_KEY, JSON.stringify(live));
  } catch {
    // storage refused (private mode, full): this session ends unreported
  }
}

/** The clean end: the mark taken away. */
export function clear(keep: Keep | null): void {
  try {
    keep?.removeItem(LIVE_KEY);
  } catch {
    // nothing kept
  }
}

/** The mark kept, taken away (null: none, or a storage that refuses). */
function take(keep: Keep | null): string | null {
  try {
    const text = keep?.getItem(LIVE_KEY) ?? null;
    keep?.removeItem(LIVE_KEY);
    return text;
  } catch {
    return null;
  }
}

/** The previous session's unclean end, once (its mark taken away), as the `unclean` event's fields; null where it
 *  ended cleanly, or never kept one. `now`: ms since 1970; `t`: this page's time. */
export function previous(keep: Keep | null, now: number, t: number): Record<string, unknown> | null {
  const text = take(keep);
  if (text === null) return null;
  try {
    const live = JSON.parse(text) as Partial<Live>;
    if (typeof live.session !== "string" || typeof live.at !== "number") return null;
    return {
      t: Math.round(t),
      prev_session: live.session,
      age_ms: Math.max(0, Math.round(now - live.at)),
      prev_visible: live.visible === true,
      ...(live.beat && typeof live.beat === "object" ? { last: live.beat } : {}),
    };
  } catch {
    return null;
  }
}
