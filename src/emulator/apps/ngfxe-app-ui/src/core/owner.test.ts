// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { freeWithin, heldElsewhere, type Locks, lockOfKey, takeOver } from "./owner";

/** Locks of the test's own: the names held, and the requests asked (with their options). */
function fakeLocks(held: string[]) {
  const asked: { name: string; options: { steal?: boolean } }[] = [];
  const locks: Locks = {
    query: () => Promise.resolve({ held: held.map((name) => ({ name })) }),
    request: (name, options, callback) => {
      asked.push({ name, options });
      if (options.steal) {
        const i = held.indexOf(name);
        if (i >= 0) held.splice(i, 1);
      }
      return Promise.resolve(callback());
    },
  };
  return { locks, asked, held };
}

describe("one owner a phone across the browser's tabs", () => {
  it("names a phone card's lock as the core does, and none for an image's key", () => {
    expect(lockOfKey("phone:nokia-6220-v-a4-08")).toBe("ngfxe-phone:phones/nokia-6220-v-a4-08");
    expect(lockOfKey("images/rh20.nor")).toBeNull();
  });

  it("a browser without Web Locks holds nothing, takes nothing and waits for nothing", async () => {
    expect(await heldElsewhere("ngfxe-phone:phones/x", null)).toBe(false);
    await takeOver("ngfxe-phone:phones/x", null);
    expect(await freeWithin("ngfxe-phone:phones/x", 1000, () => false, null)).toBe(true);
  });

  it("says a lock another tab holds, and takes it over by stealing it", async () => {
    const f = fakeLocks(["ngfxe-phone:phones/x"]);
    expect(await heldElsewhere("ngfxe-phone:phones/x", f.locks)).toBe(true);
    expect(await heldElsewhere("ngfxe-phone:phones/y", f.locks)).toBe(false);
    await takeOver("ngfxe-phone:phones/x", f.locks);
    expect(f.asked).toEqual([{ name: "ngfxe-phone:phones/x", options: { steal: true } }]);
    expect(await heldElsewhere("ngfxe-phone:phones/x", f.locks)).toBe(false);
  });

  it("waits for a lock to go within its bound, and gives up when told or at the bound", async () => {
    const f = fakeLocks(["ngfxe-phone:phones/x"]);
    setTimeout(() => f.held.splice(0), 30);
    expect(await freeWithin("ngfxe-phone:phones/x", 1000, () => false, f.locks, 10)).toBe(true);
    const g = fakeLocks(["ngfxe-phone:phones/x"]);
    expect(await freeWithin("ngfxe-phone:phones/x", 40, () => false, g.locks, 10)).toBe(false);
    expect(await freeWithin("ngfxe-phone:phones/x", 1000, () => true, g.locks, 10)).toBe(false);
  });
});
