// SPDX-License-Identifier: MPL-2.0
// Whose the camera, the microphone and the speakers are (`./whoseWords.ts`): this device's in the browser, this
// computer's in the desktop app, this device's in the Android app.

import { describe, expect, it } from "vitest";

import { whoseDevices } from "./whoseWords";

describe("whose the camera, the microphone and the speakers are", () => {
  it("are this device's in the browser and this computer's in the desktop app, whose own they are", () => {
    // a phone or a tablet runs the page as much as a computer does; the desktop app runs on a computer alone
    expect(whoseDevices(false)).toBe("this device's");
    expect(whoseDevices(false, true)).toBe("This device's");
    expect(whoseDevices(true)).toBe("this computer's");
    expect(whoseDevices(true, true)).toBe("This computer's");
    expect(whoseDevices(true, false, true)).toBe("this device's");
    expect(whoseDevices(true, true, true)).toBe("This device's");
  });
});
