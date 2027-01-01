// SPDX-License-Identifier: MPL-2.0
// A core notice's subject: the live camera's and the live microphone's troubles and their recoveries name it alike, a
// snapshot that is in the downloads alone, a running phone's deleted files and a snapshot loaded into it are one too, and
// nothing else is.

import { describe, expect, it } from "vitest";

import { noticeSubject } from "./noticeSubject";
import { unsavedWords } from "./storageWords";

describe("a notice's subject", () => {
  it("is the camera or the microphone the words name, a trouble's and its recovery's alike", () => {
    expect(noticeSubject("The live camera cannot be used: it is in use")).toBe("camera");
    expect(noticeSubject("Live camera: Front")).toBe("camera");
    expect(noticeSubject("Live camera off")).toBe("camera");
    expect(noticeSubject("The live microphone cannot be used: no device")).toBe("microphone");
    expect(noticeSubject("Live microphone: Headset")).toBe("microphone");
    expect(noticeSubject("Saved")).toBeNull();
    expect(noticeSubject("1 contact added. The phone gets it when it next synchronises.")).toBe("sync");
    expect(noticeSubject("They go to the phone when it next synchronises.")).toBe("sync");
    expect(noticeSubject("Cameraman")).toBeNull();
  });

  it("is a call on its way to the phone", () => {
    expect(noticeSubject("Call from +15550123")).toBe("call");
    expect(noticeSubject("+15550123 hears the busy tone: the phone is in a call")).toBeNull();
  });

  it("is a screenshot an app saved, or could not put where it belongs", () => {
    expect(noticeSubject("Screenshot: Pictures/ngfxe/screen-20270101-120000.png")).toBe("screenshot");
    expect(noticeSubject("Screenshot: in the phone's folder alone (no room)")).toBe("screenshot");
  });

  it("is the snapshot where the storage refused it, not where it was saved", () => {
    expect(noticeSubject("The snapshot went only to your downloads: this browser's storage is full")).toBe("snapshot");
    expect(noticeSubject("Snapshot saved")).toBeNull();
  });

  it("is the load of a snapshot, refused or done, whatever names it holds, not a snapshot that was not saved", () => {
    expect(noticeSubject("Snapshot not loaded: it belongs to Camera phone, not to My phone")).toBe("load");
    expect(noticeSubject("Snapshot not loaded: phones/microphone/snapshots/a.snap: cannot read it")).toBe("load");
    expect(noticeSubject("This snapshot can't be loaded: it was made with an older version of ngfxe")).toBe("load");
    expect(noticeSubject("Snapshot loaded")).toBe("load");
    expect(noticeSubject("Snapshot not saved: the disk is full")).toBeNull();
    expect(noticeSubject("Not saved: the disk is full")).toBeNull();
  });

  it("is the deleted files of a phone that runs, whose export keeps it, not of one that has stopped", () => {
    expect(noticeSubject(unsavedWords({ why: "its file is gone", gone: true }))).toBe("gone");
    expect(noticeSubject("The browser deleted this phone's files. It is gone.")).toBeNull();
    expect(noticeSubject(unsavedWords({ why: "this browser's storage is full", gone: false }))).toBeNull();
  });
});
