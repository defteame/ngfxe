// SPDX-License-Identifier: MPL-2.0
import { afterEach, describe, expect, it, vi } from "vitest";

import { Thumbs } from "./thumbs";
import type { FileView } from "./types";

afterEach(() => {
  vi.unstubAllGlobals();
});

const file = (id: string): FileView => ({ id, kind: "jpeg", kind_by: "magic", size: 1, marks: [] });
const tick = () => new Promise((ok) => setTimeout(ok, 0));

/** A source whose bytes come when the test says. */
function held() {
  const asked: string[] = [];
  const open = new Map<string, (b: Blob) => void>();
  return {
    asked,
    come: (id: string) => open.get(id)?.(new Blob(["x"])),
    bytes: (f: FileView) => {
      asked.push(f.id);
      return new Promise<Blob>((ok) => {
        open.set(f.id, ok);
      });
    },
  };
}

describe("a list's thumbnails", () => {
  it("are made a few at a time, the last asked for first, and none that has left the view", async () => {
    vi.stubGlobal("createImageBitmap", () => Promise.reject(new Error("no decoder here")));
    const s = held();
    const t = new Thumbs(s);
    const drops = ["a", "b", "c", "d", "e", "f"].map((id) => t.want(id, file(id), () => undefined));
    expect(s.asked).toEqual(["a", "b", "c"]);
    // e leaves the view before its turn
    drops[4]?.();
    s.come("a");
    await tick();
    expect(s.asked).toEqual(["a", "b", "c", "f"]);
    s.come("b");
    await tick();
    expect(s.asked).toEqual(["a", "b", "c", "f", "d"]);
    s.come("c");
    await tick();
    expect(s.asked).toHaveLength(5);
  });

  it("read a file once for every row that wants it, and remember one that has none", async () => {
    vi.stubGlobal("createImageBitmap", () => Promise.reject(new Error("no decoder here")));
    const s = held();
    const t = new Thumbs(s);
    const given = vi.fn();
    t.want("a", file("a"), given);
    t.want("a", file("a"), given);
    s.come("a");
    await tick();
    expect(s.asked).toEqual(["a"]);
    expect(given).toHaveBeenCalledTimes(2);
    expect(t.ready("a")).toBeNull();
  });

  it("ask again for one whose bytes could not be had", async () => {
    const bytes = vi.fn(() => Promise.reject(new Error("being written")));
    const t = new Thumbs({ bytes });
    const given = vi.fn();
    t.want("a", file("a"), given);
    await tick();
    expect(given).toHaveBeenCalledWith(null);
    expect(t.ready("a")).toBeUndefined();
    t.want("a", file("a"), given);
    expect(bytes).toHaveBeenCalledTimes(2);
  });
});
