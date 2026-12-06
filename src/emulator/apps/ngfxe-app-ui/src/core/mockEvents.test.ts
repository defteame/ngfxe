// SPDX-License-Identifier: MPL-2.0
// The demo core's listeners, kept as `@ngfxe/core`'s are (its `Emitter`): a listener that throws is reported, and the
// others hear the event, and the demo core goes on as if none had.

import { afterEach, describe, expect, it, vi } from "vitest";

import { createMockCore } from "./mock";
import type { MmsSent } from "./types";

afterEach(() => {
  vi.restoreAllMocks();
});

describe("the demo core's listeners", () => {
  it("report one that throws, and tell the event to the others and what follows it", () => {
    const said = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const core = createMockCore();
    const heard: number[] = [];
    const notices: string[] = [];
    core.on("mmsSent", () => {
      throw new Error("a broken listener");
    });
    core.on("mmsSent", (m) => heard.push(m.id));
    core.on("notice", (n) => notices.push(n.text));
    const m: MmsSent = { id: 41, to: ["+100"], subject: "", folder: "", parts: [] };
    expect(() => {
      core.emitMmsSent(m);
    }).not.toThrow();
    expect(heard).toEqual([41]);
    expect(notices).toEqual(["Multimedia message 41 sent to +100"]);
    expect(said).toHaveBeenCalledTimes(1);
    core.dispose();
  });
});
