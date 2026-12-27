// SPDX-License-Identifier: MPL-2.0
// A core notice's subject: the live camera's and the live microphone's troubles and their recoveries name it alike, a
// snapshot that is in the downloads alone is one too, and nothing else is.

import { describe, expect, it } from "vitest";

import { noticeSubject } from "./noticeSubject";

describe("a notice's subject", () => {
  it("is the camera or the microphone the words name, a trouble's and its recovery's alike", () => {
    expect(noticeSubject("The live camera cannot be used: it is in use")).toBe("camera");
    expect(noticeSubject("Live camera: Front")).toBe("camera");
    expect(noticeSubject("Live camera off")).toBe("camera");
    expect(noticeSubject("The live microphone cannot be used: no device")).toBe("microphone");
    expect(noticeSubject("Live microphone: Headset")).toBe("microphone");
    expect(noticeSubject("Saved")).toBeNull();
    expect(noticeSubject("Cameraman")).toBeNull();
  });

  it("is the snapshot where the storage refused it, not where it was saved", () => {
    expect(noticeSubject("The snapshot went only to your downloads: this browser's storage is full")).toBe("snapshot");
    expect(noticeSubject("Snapshot saved")).toBeNull();
  });
});
