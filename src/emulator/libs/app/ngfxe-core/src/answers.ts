// SPDX-License-Identifier: MPL-2.0
// The core's answers as both cores (the client and the mock) read them: a failed phone state in words, the end of a
// pre-built image's download, and a cancelled request (an `AbortError`).

import type { ImageEvent } from "./api.ts";
import type { PersonalData, PhoneState } from "./generated/protocol.ts";

/** A failed phone state in words (`PhoneState::failed`); null for any other state. */
export function failure(s: PhoneState): string | null {
  // a phone the firmware reset by itself starts again
  if (typeof s === "string" || "reset" in s) {
    return null;
  }
  if ("refused" in s) {
    return s.refused.join("\n");
  }
  if ("camera_refused" in s) {
    return s.camera_refused.join("\n");
  }
  if ("old_snapshot" in s) {
    return s.old_snapshot.lines.join("\n");
  }
  if ("ended" in s) {
    return `the run ended: ${s.ended}`;
  }
  if ("sound_stopped" in s) {
    return `the sound processor stopped: ${s.sound_stopped}`;
  }
  if ("broken" in s) {
    return `the machine is broken: ${s.broken}`;
  }
  return `the session panicked: ${s.panicked}`;
}

/** A cancelled request (a build or a download): an `Error` named `AbortError`, as `fetch` throws. */
export function abortError(message: string): Error {
  const e = new Error(message);
  e.name = "AbortError";
  return e;
}

/** A save whose file the browser has no room for: an `Error` named `NoRoomError`. */
export function noRoomError(): Error {
  const e = new Error("This browser can't make a file this large");
  e.name = "NoRoomError";
  return e;
}

/** Personal data of which nothing was read yet. */
export function noPersonal(): PersonalData {
  return { found: { contacts: null, messages: null, calendar: null, calls: null }, lost: 0 };
}

/** A download's end as `fetchImage` resolves it: the library row's key, or the error it rejects with. */
export function imageEnd(e: ImageEvent): { key: string } | { error: Error } | null {
  const t = e.transfer;
  switch (t.kind) {
    case "done":
      return { key: t.key };
    case "failed":
      return { error: new Error(t.why) };
    case "cancelled":
      return { error: abortError(`${e.id}: cancelled (a later fetch resumes it)`) };
    default:
      return null;
  }
}
