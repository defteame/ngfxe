// SPDX-License-Identifier: MPL-2.0
// What a running phone takes at once of a change to its camera and microphone (`../../store/live.ts` applies it,
// `../../store/phones.ts`'s `changeRunning` keeps it).
// - Camera: the test card, a picture or this device's camera on demand changes at once; fitting or removing the camera
//   (`none`) and this device's camera always (`live`) wait for a restart.
// - Microphone: its own sound (test sound, sound file, silence) is read at start, so a change waits for a restart; this
//   device's microphone on demand, and a change back to the starting sound, apply at once.
// - The desktop app's camera and microphone access (`camera_access`, `mic_access`) is the page's own, kept at once.

import type { PhoneOptions } from "../../core/types";

/** `camera_access`, `mic_access`: allow (the phone gets this computer's camera or microphone when it uses it, unasked),
 *  deny (the test card or sound stays), or empty (asked the first time). */
export const ACCESS_ALLOW = "allow";
export const ACCESS_DENY = "deny";

export const ON_DEMAND = "Ask when the phone uses it";

/** Status's group of the camera and microphone, by its title: the microphone's alone on a phone with no camera. */
export function mediaTitle(camera: boolean): string {
  return camera ? "Camera and microphone" : "Microphone";
}

/** The camera's choices in the selects' order (`live`, a device always, is the selects' own). */
export const CAMERA_CHOICES: readonly { value: PhoneOptions["camera"]; words: string }[] = [
  { value: "ask", words: ON_DEMAND },
  { value: "pattern", words: "Test card" },
  { value: "file", words: "Picture file" },
  { value: "none", words: "None" },
];

/** The microphone's choices in the selects' order, one per kind of `mic_file` (`builtin` the test sound, `""`;
 *  `silence`, `none`; `file`, a path). `live` is the selects' own. */
export const MIC_CHOICES: readonly { value: "ask" | "builtin" | "file" | "silence"; words: string }[] = [
  { value: "ask", words: ON_DEMAND },
  { value: "builtin", words: "Test sound" },
  { value: "file", words: "Sound file" },
  { value: "silence", words: "Silence" },
];

/** The options a camera or microphone change touches. */
const MEDIA_FIELDS = ["camera", "camera_file", "mic_file", "camera_access", "mic_access"] as const;
type MediaField = (typeof MEDIA_FIELDS)[number];

/** What the running phone started with that decides what it takes at once. */
export type MediaStart = Pick<PhoneOptions, "camera" | "mic_file">;

/** The camera choices taken at once while a camera is fitted. */
const CAMERA_NOW: readonly string[] = ["pattern", "file", "ask"];

/** The sound the microphone hears of its own for `mic_file`: the test sound (also while this device's is asked for or
 *  refused), silence (also under this device's always), or a sound file. */
export function ownSound(mic: string): string {
  if (mic === "" || mic === "ask") return "builtin";
  if (mic === "none" || mic === "live") return "silence";
  return mic;
}

/** Whether a field is the camera's or the microphone's. */
export function isMediaField(k: string): k is MediaField {
  return (MEDIA_FIELDS as readonly string[]).includes(k);
}

/** `patch`'s camera and microphone fields for a phone that started with `started` and runs with `now`: what applies at
 *  once (`now`) and what waits for a restart (`later`). Other fields are in neither. */
export function mediaSplit(
  started: MediaStart,
  now: PhoneOptions,
  patch: Partial<PhoneOptions>,
): { now: Partial<PhoneOptions>; later: Partial<PhoneOptions> } {
  const at: Partial<PhoneOptions> = {};
  const later: Partial<PhoneOptions> = {};
  const camera = patch.camera ?? now.camera;
  const fitted = started.camera !== "none";
  for (const k of Object.keys(patch) as (keyof PhoneOptions)[]) {
    if (!isMediaField(k)) continue;
    const v = patch[k];
    let live: boolean;
    switch (k) {
      case "camera":
        live = fitted && CAMERA_NOW.includes(camera);
        break;
      case "camera_file":
        // a picture is the camera's at once while it is what the camera sees; else it is only kept
        live = fitted;
        break;
      case "mic_file": {
        const m = patch.mic_file ?? now.mic_file;
        live = m === "ask" || (m !== "live" && ownSound(m) === ownSound(started.mic_file));
        break;
      }
      case "camera_access":
      case "mic_access":
        live = true;
        break;
    }
    Object.assign(live ? at : later, { [k]: v });
  }
  return { now: at, later };
}
