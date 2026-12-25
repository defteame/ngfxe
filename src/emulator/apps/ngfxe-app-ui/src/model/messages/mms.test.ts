// SPDX-License-Identifier: MPL-2.0
// The multimedia messages' words: the sent messages' command with their count, and when a message can go.

import { describe, expect, it } from "vitest";

import { canSendMms, filesOver, MMS_SENT, PICTURE_MAX, sentWords } from "./mms";

describe("the multimedia messages' words", () => {
  it("count the messages the phone sent once there is one", () => {
    expect(sentWords(0)).toBe(MMS_SENT);
    expect(sentWords(2)).toBe(`${MMS_SENT} (2)`);
  });

  it("let a message go with a file ready or a text, and none waiting or refused", () => {
    expect(canSendMms("", "ready", "none")).toBe(true);
    expect(canSendMms("hello", "none", "none")).toBe(true);
    expect(canSendMms("  ", "none", "none")).toBe(false);
    expect(canSendMms("hello", "reading", "none")).toBe(false);
    expect(canSendMms("hello", "failed", "none")).toBe(false);
    expect(canSendMms("", "none", "ready")).toBe(true);
    expect(canSendMms("", "ready", "reading")).toBe(false);
    expect(canSendMms("hello", "none", "failed")).toBe(false);
  });

  it("say when a picture and a sound or a video are too large together", () => {
    expect(filesOver(1000, PICTURE_MAX - 1000)).toBeUndefined();
    expect(filesOver(PICTURE_MAX, 0)).toBeUndefined();
    expect(filesOver(1000, PICTURE_MAX - 999)).toMatch(/^Too large with the picture: a message takes /);
  });
});
