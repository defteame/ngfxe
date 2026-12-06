// SPDX-License-Identifier: MPL-2.0
// The key map's errors as the editor lists them: a list at an error's end said once, with the first error that ends
// with it.

import { describe, expect, it } from "vitest";

import { verdictLines } from "./verdictLines";

describe("the key map's errors", () => {
  it("say the phone's keys once, with the first error that names them", () => {
    expect(
      verdictLines([
        "line 2: 'nokey' is not a key of this phone (its keys: 1 lsk)",
        "line 3: 'nothing' is not a key of this phone (its keys: 1 lsk)",
        "line 4: 'Hyper' is not a PC key (a W3C key code such as KeyA)",
        "line 5: '' has no phone key",
      ]),
    ).toEqual([
      "line 2: 'nokey' is not a key of this phone (its keys: 1 lsk)",
      "line 3: 'nothing' is not a key of this phone",
      "line 4: 'Hyper' is not a PC key (a W3C key code such as KeyA)",
      "line 5: '' has no phone key",
    ]);
  });
});
