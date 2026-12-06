// SPDX-License-Identifier: MPL-2.0
// A captured sound's words (LLE mode's whole sounds, `sound-lle-YYYYMMDD-HHMMSS.wav`): when it was captured (its name's
// UTC stamp, `ngfxe_app_model::folder::stamped`, in the person's own time, with the date where not today) and its
// length.

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** When the sound `name` was captured, ms since 1970, by its name's stamp; null without one. */
export function takeAt(name: string): number | null {
  const m = /^sound-lle-(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})(\d{2})/.exec(name);
  if (!m) return null;
  const [y, mo, d, h, mi, s] = m.slice(1).map(Number) as [number, number, number, number, number, number];
  return Date.UTC(y, mo - 1, d, h, mi, s);
}

/** When a sound was captured: `14:03:21`, or `3 Nov, 15:00:01` on another day than `now`. */
export function capturedWords(at: number, now: number): string {
  const t = new Date(at);
  const today = new Date(now);
  const two = (n: number) => String(n).padStart(2, "0");
  const time = `${two(t.getHours())}:${two(t.getMinutes())}:${two(t.getSeconds())}`;
  const sameDay =
    t.getFullYear() === today.getFullYear() && t.getMonth() === today.getMonth() && t.getDate() === today.getDate();
  return sameDay ? time : `${String(t.getDate())} ${MONTHS[t.getMonth()] ?? ""}, ${time}`;
}

/** A sound's length: `2.4 s`. */
export function lengthWords(seconds: number): string {
  return `${seconds.toFixed(1)} s`;
}
