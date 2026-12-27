// SPDX-License-Identifier: MPL-2.0
// What a core notice is about, where a later notice can say the trouble is over: the live camera, the live microphone
// (one that cannot be used, then `Live camera: Front`, or `Live camera off`). A toast of the trouble stays until it is
// dismissed; posted under its subject (`../../app/Toasts.tsx`), the notice that ends the trouble takes it away. And a
// snapshot the browser's storage refused, whose words take the place of its file's *Sent to your downloads*. And
// the files of a running phone that its browser deleted: said once, with *Export phone instance…*, until the phone stops.
// And entries that wait for the phone's next synchronisation: untrue once that is under way.

import { FILES_DELETED } from "./storageWords";

/** A notice's subject: the live camera, the live microphone, a snapshot that is in the downloads alone, the running
 *  phone's files its browser deleted, or entries that wait for the phone's next synchronisation. */
export type NoticeSubject = "camera" | "microphone" | "snapshot" | "gone" | "sync";

/** The subject a core notice's words name, if any. */
export function noticeSubject(text: string): NoticeSubject | null {
  if (text.startsWith(`${FILES_DELETED} Export`)) return "gone";
  if (text.startsWith("The snapshot went only to your downloads")) return "snapshot";
  if (text.endsWith("when it next synchronises.")) return "sync";
  if (/\bcamera\b/i.test(text)) return "camera";
  if (/\bmicrophone\b/i.test(text)) return "microphone";
  return null;
}
