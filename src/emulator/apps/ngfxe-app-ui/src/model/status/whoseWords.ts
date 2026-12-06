// SPDX-License-Identifier: MPL-2.0
// Whose the camera, microphone and speakers are: the desktop app opens this computer's own; the page may run on a
// phone, a tablet or a computer, so its are this device's.

/** Whose a camera, microphone or the speakers are: this computer's in the desktop app (`host`, `host_capture`), else
 *  this device's. `capital`: at the start of a line. */
export function whoseDevices(host: boolean, capital = false): string {
  const w = host ? "this computer's" : "this device's";
  return capital ? w.charAt(0).toUpperCase() + w.slice(1) : w;
}
