// SPDX-License-Identifier: MPL-2.0
// What a running phone takes at once of a change to its camera and microphone (`./mediaLive.ts`), and what waits for a
// restart.

import { DEFAULT_OPTIONS } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import { mediaSplit, ownSound, type MediaStart } from "./mediaLive";

const started = (camera: MediaStart["camera"], mic_file: string): MediaStart => ({ camera, mic_file });

describe("a change to the camera and the microphone while the phone runs", () => {
  it("takes the camera's test card, a picture and your device's at once, while a camera is fitted", () => {
    const now = { ...DEFAULT_OPTIONS, camera: "ask" as const };
    expect(mediaSplit(started("ask", "ask"), now, { camera: "pattern" })).toEqual({
      now: { camera: "pattern" },
      later: {},
    });
    expect(mediaSplit(started("pattern", ""), now, { camera: "file", camera_file: "media/card.png" })).toEqual({
      now: { camera: "file", camera_file: "media/card.png" },
      later: {},
    });
    expect(mediaSplit(started("file", ""), now, { camera: "ask" }).now).toEqual({ camera: "ask" });
    // a camera taken away, or fitted, or your device's always (opened when the phone starts): on restart
    expect(mediaSplit(started("pattern", ""), now, { camera: "none" })).toEqual({ now: {}, later: { camera: "none" } });
    expect(mediaSplit(started("none", ""), now, { camera: "pattern" })).toEqual({
      now: {},
      later: { camera: "pattern" },
    });
    expect(mediaSplit(started("pattern", ""), now, { camera: "live" }).later).toEqual({ camera: "live" });
  });

  it("takes your device's microphone at once, and the phone's own sound only back to what it started with", () => {
    const now = { ...DEFAULT_OPTIONS, mic_file: "ask" };
    // a new phone's: your device's on demand, the test sound under it
    expect(mediaSplit(started("ask", "ask"), now, { mic_file: "" })).toEqual({ now: { mic_file: "" }, later: {} });
    expect(mediaSplit(started("ask", ""), { ...now, mic_file: "" }, { mic_file: "ask" }).now).toEqual({
      mic_file: "ask",
    });
    // another sound of the phone's own: the session's, read when it starts
    expect(mediaSplit(started("ask", "ask"), now, { mic_file: "media/hello.wav" })).toEqual({
      now: {},
      later: { mic_file: "media/hello.wav" },
    });
    expect(mediaSplit(started("ask", "media/hello.wav"), now, { mic_file: "media/hello.wav" }).now).toEqual({
      mic_file: "media/hello.wav",
    });
    expect(mediaSplit(started("ask", ""), now, { mic_file: "none" }).later).toEqual({ mic_file: "none" });
    expect(mediaSplit(started("ask", ""), now, { mic_file: "live" }).later).toEqual({ mic_file: "live" });
  });

  it("keeps the desktop's answers at once, and leaves the other options to the others", () => {
    const now = DEFAULT_OPTIONS;
    expect(
      mediaSplit(started("ask", "ask"), now, { camera_access: "allow", mic_access: "deny", sound: false }),
    ).toEqual({
      now: { camera_access: "allow", mic_access: "deny" },
      later: {},
    });
  });

  it("knows the sound each choice of the microphone hears of its own", () => {
    expect(["", "ask", "none", "live", "a.wav"].map(ownSound)).toEqual([
      "builtin",
      "builtin",
      "silence",
      "silence",
      "a.wav",
    ]);
  });
});
