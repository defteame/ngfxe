// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { holdStill, stillAsked, type Fonts } from "./still";

/** A page's fonts as a test drives them. */
function fonts(): Fonts & { set(status: string): void } {
  const t = new EventTarget() as Fonts & { set(status: string): void; status: string };
  t.status = "loading";
  let done!: () => void;
  const ready = new Promise<void>((ok) => {
    done = ok;
  });
  Object.defineProperty(t, "ready", { value: ready });
  t.set = (status) => {
    t.status = status;
    t.dispatchEvent(new Event(status === "loaded" ? "loadingdone" : "loading"));
    if (status === "loaded") done();
  };
  return t;
}

describe("the still page", () => {
  it("is asked for by still=1 alone", () => {
    expect(stillAsked("?core=demo&still=1")).toBe(true);
    for (const no of ["", "?still=0", "?still=yes", "?core=demo"]) expect(stillAsked(no)).toBe(false);
  });

  it("marks the root, and says its fonts loaded only while none is loading", async () => {
    const root = document.createElement("html");
    const f = fonts();
    holdStill(root, f);
    expect(root.dataset.still).toBe("");
    expect(root.dataset.fontsReady).toBeUndefined();
    f.set("loaded");
    await Promise.resolve();
    expect(root.dataset.fontsReady).toBe("");
    f.set("loading");
    expect(root.dataset.fontsReady).toBeUndefined();
    f.set("loaded");
    expect(root.dataset.fontsReady).toBe("");
  });
});
