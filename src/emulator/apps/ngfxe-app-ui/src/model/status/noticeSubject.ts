// SPDX-License-Identifier: MPL-2.0
// What a core notice is about, where a later notice can say the trouble is over: the live camera, the live microphone
// (one that cannot be used, then `Live camera: Front`, or `Live camera off`). A toast of the trouble stays until it is
// dismissed; posted under its subject (`../../app/Toasts.tsx`), the notice that ends the trouble takes it away.

/** A trouble's subject: the live camera or the live microphone. */
export type NoticeSubject = "camera" | "microphone";

/** The subject a core notice's words name, if any. */
export function noticeSubject(text: string): NoticeSubject | null {
  if (/\bcamera\b/i.test(text)) return "camera";
  if (/\bmicrophone\b/i.test(text)) return "microphone";
  return null;
}
