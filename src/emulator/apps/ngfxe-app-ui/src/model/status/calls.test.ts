// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { callWords, callsOf, hangUps, nextCaller, NO_CALL, ringsFor } from "./calls";
import { emptyStatus } from "./status";

const two = (call: "active" | "held", other: "ringing" | "calling" | "held" | "active" | "clearing") => ({
  ...emptyStatus(),
  call,
  call_peer: "+1555",
  other_call: other,
  other_call_peer: "+1666",
});

describe("the phone's calls", () => {
  it("are none, one, or two with the one it speaks on first", () => {
    expect(callsOf(emptyStatus())).toEqual([]);
    expect(callsOf({ ...emptyStatus(), call: "active", call_peer: "+1555" })).toEqual([
      { call: "active", peer: "+1555" },
    ]);
    expect(callsOf(two("active", "held")).map((c) => c.peer)).toEqual(["+1555", "+1666"]);
  });

  it("say what each does: a caller beside another waits", () => {
    expect(callWords({ call: "ringing", peer: "+1555" }, false)).toBe("Ringing: +1555");
    expect(callWords({ call: "ringing", peer: "+1666" }, true)).toBe("Waiting: +1666");
    expect(callWords({ call: "held", peer: "+1666" }, true)).toBe("On hold: +1666");
  });

  it("are hung up by their numbers; the shortcut's is the one not through yet, else the one spoken on", () => {
    // nobody to hang up: the item is off and says why
    expect(hangUps(emptyStatus())).toEqual([{ words: "The caller hangs up", from: "", first: true, off: NO_CALL }]);
    expect(hangUps({ ...emptyStatus(), call: "ringing", call_peer: "+1555" })).toEqual([
      { words: "+1555 hangs up", from: "+1555", first: true },
    ]);
    expect(hangUps(two("active", "held"))).toEqual([
      { words: "+1555 hangs up", from: "+1555", first: true },
      { words: "+1666 hangs up", from: "+1666", first: false },
    ]);
    expect(hangUps(two("active", "ringing")).map((h) => h.first)).toEqual([false, true]);
    // one being cleared is not hung up again
    expect(hangUps(two("active", "clearing")).map((h) => h.from)).toEqual(["+1555"]);
  });

  it("ring for the caller that the core named, not for another one nor once answered", () => {
    const ringing = { ...emptyStatus(), call: "ringing", call_peer: "+1555" } as const;
    expect(ringsFor(ringing, "Call from +1555")).toBe(true);
    expect(ringsFor(ringing, "Call from +1666")).toBe(false);
    expect(ringsFor(two("active", "ringing"), "Call from +1666")).toBe(true);
    expect(ringsFor(two("active", "ringing"), "Call from +1555")).toBe(false);
    expect(ringsFor(emptyStatus(), "Call from +1555")).toBe(false);
  });

  it("have callers of their own: the next number is proposed where the usual one is in a call", () => {
    expect(nextCaller(null)).toBe("+15550123");
    expect(nextCaller({ ...emptyStatus(), call: "active", call_peer: "+15550123" })).toBe("+15550124");
  });
});
