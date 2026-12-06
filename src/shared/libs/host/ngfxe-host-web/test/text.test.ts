// SPDX-License-Identifier: MPL-2.0
// A thrown value as text (../src/text.ts).

import { expect, test } from "vitest";

import { asError, errorText, notJson } from "../src/text.ts";

test("an Error says its message, anything else its text", () => {
  expect(errorText(new Error("no file"))).toBe("no file");
  expect(errorText("plain")).toBe("plain");
  expect(errorText(42)).toBe("42");
  expect(errorText(null)).toBe("null");
});

test("a thrown value as an Error: an Error itself, anything else wrapped with its text", () => {
  const e = new TypeError("no file");
  expect(asError(e)).toBe(e);
  expect(asError("plain")).toBeInstanceOf(Error);
  expect(asError("plain").message).toBe("plain");
  expect(asError(42).message).toBe("42");
});

test("a JSON refusal names what did not parse and the parser's words", () => {
  let thrown: unknown;
  try {
    JSON.parse("{");
  } catch (e) {
    thrown = e;
  }
  expect(notJson("skin.json", thrown)).toBe(`skin.json is not JSON: ${(thrown as Error).message}`);
  expect(notJson("the draft", "bad")).toBe("the draft is not JSON: bad");
});
