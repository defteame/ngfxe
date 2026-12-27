// SPDX-License-Identifier: MPL-2.0
// What the card says of a file the phone sent (`./came.ts`): coming with how much is here, here, saved, broken off.

import { describe, expect, it } from "vitest";

import type { ReceivedFile } from "../../core/types";
import { came, camePercent, howItComes, nameOfCame } from "./came";

const PHOTO: ReceivedFile = {
  id: "received/1",
  name: "Harbour.jpg",
  kind: "jpeg",
  kind_by: "magic",
  size: 23_480,
  stage: { stage: "here" },
};
const at = (stage: ReceivedFile["stage"], saved = false) => came({ ...PHOTO, stage }, saved);

describe("a file from the phone", () => {
  it("says how much of it is here while it comes, a share only where its length is known", () => {
    expect(at({ stage: "coming", done: 10_096, total: 23_480 })).toEqual({
      tone: "quiet",
      line: "Coming… 42 %",
      facts: ["10.1 KB of 23.5 KB"],
    });
    expect(at({ stage: "coming", done: 10_096 })).toEqual({
      tone: "quiet",
      line: "Coming…",
      facts: ["10.1 KB so far"],
    });
    expect(camePercent({ ...PHOTO, stage: { stage: "coming", done: 9, total: 3 } })).toBe(100);
    expect(camePercent(PHOTO)).toBeNull();
  });

  it("says what it is once it is here, and that it is saved only then", () => {
    expect(at({ stage: "here" })).toEqual({ tone: "quiet", facts: ["JPEG picture", "23.5 KB"] });
    expect(at({ stage: "here" }, true)).toEqual({ tone: "good", line: "Saved", facts: ["23.5 KB"] });
  });

  it("says what to do about one that broke off", () => {
    expect(at({ stage: "broken" })).toEqual({
      tone: "bad",
      line: "Not all of it came. Send it again on the phone.",
      facts: [],
    });
  });

  it("says what to do about pictures the list had no room for, by its name or by how many they are", () => {
    const stage = { stage: "not_kept", files: 1 } as const;
    expect(at(stage)).toEqual({
      tone: "bad",
      line: "Not kept: this list is full. Remove some files here, then send it again on the phone.",
      facts: [],
    });
    expect(nameOfCame({ ...PHOTO, stage })).toBe("Harbour.jpg");
    expect(nameOfCame({ ...PHOTO, stage: { ...stage, files: 3 } })).toBe("3 pictures");
  });

  it("has a name for one without, and tells how to send one", () => {
    const { name: _, ...nameless } = PHOTO;
    expect(nameOfCame(nameless)).toBe("A file without a name");
    expect(howItComes("ngfxe PC")).toContain("pick “ngfxe PC”");
  });
});
