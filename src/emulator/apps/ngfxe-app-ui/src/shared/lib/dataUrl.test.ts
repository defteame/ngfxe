// SPDX-License-Identifier: MPL-2.0
// `data:` URLs: a file's octets as one, and one read back (its parts, its octets, its text as UTF-8).

import { describe, expect, it } from "vitest";

import { dataUrlBytes, dataUrlOctets, dataUrlOf, dataUrlParts, dataUrlText } from "./dataUrl";

describe("a file as a data: URL", () => {
  it("carries its octets in base64 with its type", async () => {
    const url = await dataUrlOf(new Blob(["hi"], { type: "text/plain" }));
    expect(url).toMatch(/^data:text\/plain[^,]*;base64,aGk=$/);
  });
});

describe("a data: URL read back", () => {
  it("splits its media type, its encoding and its data", () => {
    expect(dataUrlParts("data:image/svg+xml;charset=utf-8;base64,PHN2Zy8+")).toEqual({
      type: "image/svg+xml;charset=utf-8",
      base64: true,
      data: "PHN2Zy8+",
    });
    expect(dataUrlParts("data:,a%20b")).toEqual({ type: "", base64: false, data: "a%20b" });
  });

  it("counts a data: URL's octets", () => {
    expect(dataUrlOctets("data:image/jpeg;base64,AAAA")).toBe(3);
    expect(dataUrlOctets("data:image/jpeg;base64,QUI=")).toBe(2);
    expect(dataUrlOctets("data:image/jpeg;base64,QQ==")).toBe(1);
    expect(dataUrlOctets("data:text/plain,hello")).toBe(5);
    expect(dataUrlOctets("not a URL")).toBe(0);
  });

  it("is none without a comma, or for another kind of URL", () => {
    expect(dataUrlParts("data:image/png;base64")).toBeNull();
    expect(dataUrlParts("blob:x,y")).toBeNull();
    expect(dataUrlBytes("data:image/png;base64")).toBeNull();
    expect(dataUrlText("https://example.com/a,b")).toBeNull();
  });

  it("decodes base64 and percent-encoded data to the same octets", () => {
    const text = "<svg>é</svg>";
    const b64 = `data:image/svg+xml;base64,${btoa(String.fromCharCode(...new TextEncoder().encode(text)))}`;
    const pct = `data:image/svg+xml,${encodeURIComponent(text)}`;
    expect(dataUrlBytes(b64)).toEqual(new TextEncoder().encode(text));
    expect(dataUrlBytes(pct)).toEqual(new TextEncoder().encode(text));
    expect(dataUrlText(b64)).toBe(text);
    expect(dataUrlText(pct)).toBe(text);
  });

  it("is none where the data does not decode", () => {
    expect(dataUrlBytes("data:;base64,@@@")).toBeNull();
    expect(dataUrlText("data:,%E0%A4%A")).toBeNull();
  });
});
