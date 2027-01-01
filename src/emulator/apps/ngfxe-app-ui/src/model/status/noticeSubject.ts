// SPDX-License-Identifier: MPL-2.0
// What a core notice is about, where a later notice can say the trouble is over: the live camera, the live microphone
// (one that cannot be used, then `Live camera: Front`, or `Live camera off`). A toast of the trouble stays until it is
// dismissed; posted under its subject (`../../app/Toasts.tsx`), the notice that ends the trouble takes it away. And a
// snapshot the browser's storage refused, whose words take the place of its file's *Sent to your downloads*. And
// the files of a running phone that its browser deleted: said once, with *Export phone instance…*, until the phone stops.
// And entries that wait for the phone's next synchronisation: untrue once that is under way. And a snapshot that did not
// load into the running phone: said until one loads, or that phone stops or starts again. And a call on its way to the
// phone: said until it rings (`./calls.ts`). And a screenshot, whose place a toast says where no bar does.

import { FILES_DELETED } from "./storageWords";

/** A notice's subject: the live camera, the live microphone, a snapshot that is in the downloads alone, the running
 *  phone's files its browser deleted, entries that wait for the phone's next synchronisation, a snapshot loaded into
 *  the running phone, a call on its way to it, or a screenshot. */
export type NoticeSubject = "camera" | "microphone" | "snapshot" | "gone" | "sync" | "load" | "call" | "screenshot";

/** How the host's notice of a screenshot begins, before the place of its file or why it has none there. */
export const SCREENSHOT_AT = "Screenshot: ";

/** The subject a core notice's words name, if any. */
export function noticeSubject(text: string): NoticeSubject | null {
  if (text.startsWith(`${FILES_DELETED} Export`)) return "gone";
  // before the words of a file's or a phone's own name, which these hold
  if (/^(Snapshot (not )?loaded\b|This snapshot can't be loaded\b)/.test(text)) return "load";
  if (text.startsWith("The snapshot went only to your downloads")) return "snapshot";
  if (text.startsWith("Call from ")) return "call";
  if (text.startsWith(SCREENSHOT_AT)) return "screenshot";
  if (text.endsWith("when it next synchronises.")) return "sync";
  if (/\bcamera\b/i.test(text)) return "camera";
  if (/\bmicrophone\b/i.test(text)) return "microphone";
  return null;
}
