// SPDX-License-Identifier: MPL-2.0
// What the phone wants of this device's camera or microphone, in words, by how that stands (`../../../store/live.ts`):
// - asking: "The phone requests access to your camera", "Allow it in the browser's prompt.", *Test card* (the desktop
//   app asks in its own dialog, `../dialogs/MediaAccessDialog.tsx`);
// - denied: "Camera access is blocked" and where to allow it (`mediaWhere.ts`), said as a refusal without asking where
//   it came at once, *Test card*, *Ask again*; or "No camera found", "Your camera is busy" where that is why;
// - declined: "The phone sees a test card", *Use your camera* (none where the desktop's kept answer is Don't allow).
// The microphone's the same, with the test sound. A grant the browser kept opens with no word, and nothing is said once
// the phone has stopped using its kind.

import { blockedBody, type IosBrowser } from "../../../model/options/mediaWhere";
import type { AskSide, LiveKind } from "../../../store/state";

export interface AskWords {
  title: string;
  body: string;
  /** The button that asks for this device's own; null: none. */
  allow: string | null;
  /** The button that keeps the phone's own; null: none. */
  keep: string | null;
}

/** What is said of a kind, or null where there is nothing to answer (`browser`: on iOS, Safari or another app). */
export function askWords(
  kind: LiveKind,
  a: AskSide,
  host: boolean,
  browser: IosBrowser | null = null,
): AskWords | null {
  const [one, One, own, keep] =
    kind === "camera"
      ? ["camera", "Camera", "a test card", "Test card"]
      : ["microphone", "Microphone", "the built-in sound", "Test sound"];
  const sees = kind === "camera" ? "sees" : "hears";
  switch (a.state) {
    case "asking":
      // a prompt left open after the phone is done: the browser's stays, the words go; the desktop app asks in its own
      // dialog
      if (!a.prompt || !a.inUse || host) return null;
      return {
        title: `The phone requests access to your ${one}`,
        body: "Allow it in the browser's prompt.",
        allow: null,
        keep,
      };
    case "denied": {
      if (!a.inUse) return null;
      const [title, body] =
        a.reason === "missing"
          ? [`No ${one} found`, `Connect a ${one}, then Ask again.`]
          : a.reason === "busy"
            ? [`Your ${one} is busy`, `Close the app using it, then Ask again.`]
            : a.reason === "failed"
              ? [`Your ${one} is not available`, `${a.refusal ?? `The ${one} did not start`}.`]
              : host
                ? [
                    `${One} access is blocked`,
                    `Allow it in Windows Settings › Privacy & security › ${One}, then Ask again.`,
                  ]
                : [`${One} access is blocked`, blockedBody(One, browser, a.unasked)];
      return { title, body, allow: "Ask again", keep };
    }
    case "declined":
      // kept to the phone's own by the person's kept answer (the desktop's Don't allow): nothing
      if (!a.inUse || a.answered) return null;
      return {
        title: `The phone ${sees} ${own}`,
        body: "Not requested again until the phone restarts.",
        allow: `Use your ${one}`,
        keep: null,
      };
    case "idle":
    case "live":
      return null;
  }
}
