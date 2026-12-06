// SPDX-License-Identifier: MPL-2.0
// Which rows carry a caption where the form is: the exception alone, never the norm.

import { describe, expect, it } from "vitest";

import { MARK_WORDS, markShown } from "./kinds";

describe("a row's caption", () => {
  it("marks only what informs: fixed once made on a new phone, the restart where a phone runs", () => {
    // a new phone's form: only what is fixed once the phone is made
    expect(markShown("fixed", "new")).toBe("fixed");
    expect(markShown("on_restart", "new")).toBeNull();
    expect(markShown("live", "new")).toBeNull();
    // a stopped phone's: nothing runs, the identity is facts
    expect(markShown("fixed", "stopped")).toBeNull();
    expect(markShown("on_restart", "stopped")).toBeNull();
    // the running phone's: On restart where a change waits for one, a waiting change said so whatever its kind
    expect(markShown("on_restart", "running")).toBe("restart");
    expect(markShown("live", "running")).toBeNull();
    expect(markShown("fixed", "running")).toBeNull();
    expect(markShown("on_restart", "running", true)).toBe("waiting");
    expect(markShown("live", "running", true)).toBe("waiting");
    expect(MARK_WORDS).toEqual({
      fixed: "Can't change later",
      restart: "On restart",
      waiting: "Waiting for restart",
    });
  });
});
