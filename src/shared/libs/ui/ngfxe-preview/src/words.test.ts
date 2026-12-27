// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { badgesOf } from "./MarkBadges";
import type { FileView } from "./types";
import { factsOf, kindWords, phoneTime, rowFacts, storedAsWords } from "./words";

const size = (n: number) => `${String(n)} B`;
const file = (f: Partial<FileView>): FileView => ({
  id: "1",
  name: "Image001.jpg",
  kind: "jpeg",
  kind_by: "magic",
  size: 22,
  marks: [],
  ...f,
});

describe("a file's words", () => {
  it("say its size, kind, time and what the host adds", () => {
    expect(rowFacts(file({ time: "2004-12-07T18:03:00" }), size, ["Graphics"])).toEqual([
      "22 B",
      "JPEG picture",
      "7 Dec 2004 18:03",
      "Graphics",
    ]);
    expect(rowFacts(file({}), size)).toEqual(["22 B", "JPEG picture"]);
  });

  it("read the phone's time as written, in no zone, and nothing that is no time", () => {
    expect(phoneTime("2004-01-31T00:05:59")).toBe("31 Jan 2004 00:05");
    expect(phoneTime("2004-13-01T00:00:00")).toBeNull();
    expect(phoneTime("yesterday")).toBeNull();
    expect(phoneTime(undefined)).toBeNull();
  });

  it("say where the phone's store and the bytes disagree", () => {
    expect(storedAsWords({ kind: "amr", stored_as: "midi" })).toBe("Stored as a MIDI tone; it is an AMR recording.");
    expect(storedAsWords({ kind: "midi", stored_as: "midi" })).toBeNull();
    expect(storedAsWords({ kind: "midi" })).toBeNull();
  });
});

describe("a file's marks", () => {
  it("are badges, the forward lock a fact alone", () => {
    const marks = ["cut-short", "forward-locked", "prebuilt"] as const;
    expect(badgesOf(marks)).toEqual(["prebuilt", "cut-short"]);
    const facts = factsOf(file({ marks }), size);
    expect(facts).toContainEqual({ name: "Attributes", value: "Forward-locked on the phone" });
    expect(facts).toContainEqual({ name: "State", value: "The phone stopped while writing it." });
  });

  it("stand beside what the picture measures, an animation's frames with its kind", () => {
    const facts = factsOf(file({ kind: "gif" }), size, [{ name: "Folder", value: "Graphics" }], {
      width: 128,
      height: 96,
      frames: 10,
    });
    expect(facts).toEqual([
      { name: "Kind", value: "GIF picture, 10 frames" },
      { name: "Dimensions", value: "128 × 96 pixels" },
      { name: "Size", value: "22 B" },
      { name: "Folder", value: "Graphics" },
    ]);
    expect(kindWords("gif")).toBe("GIF picture");
  });
});
