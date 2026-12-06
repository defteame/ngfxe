// SPDX-License-Identifier: MPL-2.0
// The event emitter both cores keep their listeners in, and an app's own core may use (`@ngfxe/core`'s `Emitter`): a
// listener called with each event of its name in the order the listeners were added, removed by what `on` returns, and
// a listener that throws reported without stopping the others or the emitter's caller.

import { afterEach, describe, expect, it, vi } from "vitest";

import { Emitter } from "../src/index.ts";

interface Events {
  tick: { n: number };
  tock: { s: string };
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("the event emitter", () => {
  it("calls each listener of a name in the order they came, until its removal", () => {
    const e = new Emitter<Events>();
    const got: string[] = [];
    const offA = e.on("tick", (t) => got.push(`a${String(t.n)}`));
    e.on("tick", (t) => got.push(`b${String(t.n)}`));
    e.on("tock", (t) => got.push(t.s));
    e.emit("tick", { n: 1 });
    offA();
    e.emit("tick", { n: 2 });
    e.emit("tock", { s: "t" });
    e.clear();
    e.emit("tick", { n: 3 });
    expect(got).toEqual(["a1", "b1", "b2", "t"]);
  });

  it("reports a listener that throws, and calls the others", () => {
    const said = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const e = new Emitter<Events>();
    const got: number[] = [];
    e.on("tick", () => {
      throw new Error("a broken listener");
    });
    e.on("tick", (t) => got.push(t.n));
    expect(() => {
      e.emit("tick", { n: 7 });
    }).not.toThrow();
    expect(got).toEqual([7]);
    expect(said).toHaveBeenCalledTimes(1);
    expect(String(said.mock.calls[0]?.[0])).toMatch(/a listener of "tick" threw/);
  });
});
