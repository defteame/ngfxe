// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { bookmarkOf, noPictureText } from "./special";

describe("a special text", () => {
  it("is a bookmark with an address and a name", () => {
    expect(bookmarkOf("http://wap.operator/", " News ")).toBe("http://wap.operator/ News");
    expect(bookmarkOf("wap.operator", "News")).toBeNull();
    expect(bookmarkOf("http://wap.operator/", " ")).toBeNull();
  });

  it("has a text under its picture in the network's letters", () => {
    expect(noPictureText("Grüße")).toBeNull();
    expect(noPictureText("")).toBeNull();
    expect(noPictureText("Привіт")).toBe("letters");
    expect(noPictureText("a\tb")).toBe("letters");
    expect(noPictureText("x".repeat(120))).toBeNull();
    expect(noPictureText("x".repeat(121))).toBe("long");
  });
});
