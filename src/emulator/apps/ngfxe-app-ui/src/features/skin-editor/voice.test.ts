// SPDX-License-Identifier: MPL-2.0
// The editor's voice: a refusal said in the live region and shown in the hint line, let go once what it was about ends.

import { describe, expect, it } from "vitest";

import type { SkinPackage } from "@ngfxe/core";

import { testPackage } from "../../test/skinDoc";
import { createSession } from "./session";
import { quiet, refuse, say, voiceOf } from "./voice";

const PKG: SkinPackage = {
  id: "test-voice",
  title: "A test voice",
  built_in: false,
  skins: [],
  fits: [],
  findings: [],
  files: [],
  front: null,
};

describe("the editor's voice", () => {
  it("shows a refusal in the hint line until what it was about ends; what is said stays said", () => {
    const s = createSession(PKG, testPackage(), {});
    refuse(s, "Escape again discards 3 points · Enter: close");
    expect(voiceOf(s).getState().notice?.words).toBe("Escape again discards 3 points · Enter: close");
    quiet(s);
    expect(voiceOf(s).getState().notice).toBeNull();
    expect(voiceOf(s).getState().said.words).toBe("Escape again discards 3 points · Enter: close");
    say(s, "Key volup placed");
    quiet(s);
    expect(voiceOf(s).getState().said.words).toBe("Key volup placed");
  });
});
