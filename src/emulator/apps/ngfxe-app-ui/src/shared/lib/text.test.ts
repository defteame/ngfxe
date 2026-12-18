// SPDX-License-Identifier: MPL-2.0
// The page's small words: what was thrown, a program's dashes and its words as a sentence, a path's file's name.

import { describe, expect, it } from "vitest";

import { afterColon, baseName, dashes, errorText, sentence } from "./text";

describe("the page's small words", () => {
  it("start a reason said after a colon in lower case, a name's letters kept", () => {
    expect(afterColon("The files need 40.0 MB.")).toBe("the files need 40.0 MB.");
    expect(afterColon("A file to delete is gone.")).toBe("a file to delete is gone.");
    expect(afterColon("MP3 files only.")).toBe("MP3 files only.");
    expect(afterColon("Song.mp3: too large")).toBe("Song.mp3: too large");
    expect(afterColon("")).toBe("");
  });

  it("say what was thrown, an error by its message", () => {
    expect(errorText(new Error("no"))).toBe("no");
    expect(errorText("plain")).toBe("plain");
  });

  it("write a program's \" -- \" as the page's dash", () => {
    expect(dashes("ngfxe -- Nokia 6220 -- RH-20")).toBe("ngfxe — Nokia 6220 — RH-20");
    expect(dashes("a--b")).toBe("a--b");
  });

  it("end a program's words with a full stop where they have none", () => {
    expect(sentence("`demo-phone` is a built-in skin's id: give yours another")).toBe(
      "`demo-phone` is a built-in skin's id: give yours another.",
    );
    expect(sentence("Saved.")).toBe("Saved.");
    expect(sentence("Really?")).toBe("Really?");
    expect(sentence("")).toBe("");
  });

  it("take a path's file's name, either kind of slash", () => {
    expect(baseName("C:\\phones\\mic.wav")).toBe("mic.wav");
    expect(baseName("images/a/b.nor")).toBe("b.nor");
    expect(baseName("plain")).toBe("plain");
  });
});
