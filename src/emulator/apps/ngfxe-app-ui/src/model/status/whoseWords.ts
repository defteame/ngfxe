// SPDX-License-Identifier: MPL-2.0
// Whose the camera, microphone and speakers are: the desktop app opens this computer's own; the page may run on a
// phone, a tablet or a computer, and the Android app on a phone or a tablet, so theirs are this device's.

import { host } from "../../core/env";

/** Whose a camera, microphone or the speakers are: this computer's in the desktop app (`own`: the host opens its own,
 *  `host_capture`), else this device's. `capital`: at the start of a line. */
export function whoseDevices(own: boolean, capital = false, android: boolean = host() === "android"): string {
  const w = own && !android ? "this computer's" : "this device's";
  return capital ? w.charAt(0).toUpperCase() + w.slice(1) : w;
}
