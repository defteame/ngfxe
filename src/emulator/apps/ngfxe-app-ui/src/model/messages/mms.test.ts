// SPDX-License-Identifier: MPL-2.0
// The multimedia messages' words: the sent messages' command with their count, and when a message can go.

import { describe, expect, it } from "vitest";

import { canSendMms, MMS_SENT, sentWords } from "./mms";

describe("the multimedia messages' words", () => {
  it("count the messages the phone sent once there is one", () => {
    expect(sentWords(0)).toBe(MMS_SENT);
    expect(sentWords(2)).toBe(`${MMS_SENT} (2)`);
  });

  it("let a message go with a picture fitted, or a text with no picture waiting or refused", () => {
    expect(canSendMms("", "ready")).toBe(true);
    expect(canSendMms("hello", "none")).toBe(true);
    expect(canSendMms("  ", "none")).toBe(false);
    expect(canSendMms("hello", "reading")).toBe(false);
    expect(canSendMms("hello", "failed")).toBe(false);
  });
});
