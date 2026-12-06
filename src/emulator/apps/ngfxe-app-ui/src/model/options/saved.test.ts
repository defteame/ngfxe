// SPDX-License-Identifier: MPL-2.0
// A Save waiting for the core's listing (`./saved.ts`): the comparison of a Save with a listing, each way a Save ends,
// and an earlier listing, which takes nothing back.

import { describe, expect, it } from "vitest";

import type { Library, PhoneOptions } from "../../core/types";
import { defaultOptions } from "./options";
import { failed, listed, normalOptions, overSaved, sameOptions, save, startedOrStopped, takenOver } from "./saved";

const KEY = "phone:a";
const opts = (o: Partial<PhoneOptions>): PhoneOptions => ({ ...defaultOptions(), ...o });

/** A listing of the phones `keys`, `KEY`'s own options `own` (none where null). */
function listing(own: PhoneOptions | null, keys = [KEY]): Library {
  return {
    phones: keys.map((key) => ({ key })),
    options: own === null ? [] : [[KEY, own]],
    defaults: defaultOptions(),
  } as unknown as Library;
}

const ownIn = (lib: Library) => lib.options.find(([k]) => k === KEY)?.[1];
const before = opts({ scale: 2 });
const chosen = opts({ scale: 3, views: ["front", "back", "left"] });
const waiting = () => save({}, KEY, chosen, before, before);

describe("a Save and a listing compared", () => {
  it("as the core keeps them: the views a set, the Pop-Port's line alone none, a missing field the default", () => {
    expect(sameOptions(chosen, opts({ scale: 3, views: ["left", "front", "back"] }))).toBe(true);
    expect(sameOptions(opts({ pop_port: "empty" }), opts({ pop_port: "" }))).toBe(true);
    expect(sameOptions({ scale: 3 }, opts({ scale: 3 }))).toBe(true);
    expect(sameOptions(chosen, opts({ scale: 4, views: ["front", "back", "left"] }))).toBe(false);
    expect(sameOptions(opts({ pop_port: "car-kit" }), opts({ pop_port: "" }))).toBe(false);
    expect(normalOptions({ views: ["left", "front"] }).views).toEqual(["front", "left"]);
  });
});

describe("a Save waiting for the core's listing", () => {
  it("is not taken back by a listing of before it: the options saved shown over it", () => {
    const r = listed(waiting(), listing(before));
    expect(r.ended).toEqual([]);
    expect(r.of[KEY]?.options).toEqual(chosen);
    expect(ownIn(r.lib)).toEqual(chosen);
  });

  it("ends kept when a listing carries the options saved, compared as the core keeps them", () => {
    const r = listed(waiting(), listing(opts({ scale: 3, views: ["left", "front", "back"] })));
    expect(r.ended).toEqual([[KEY, "kept"]]);
    expect(r.of).toEqual({});
    // the listing itself shown
    expect(ownIn(r.lib)?.views).toEqual(["left", "front", "back"]);
  });

  it("ends failed when the core says it could not keep that phone's options: the library shows its own again", () => {
    const of = listed(waiting(), listing(before)).of;
    const shown = overSaved(listing(before), of);
    const r = failed(of, KEY, shown);
    expect(r.ended).toBe(true);
    expect(r.of).toEqual({});
    expect(r.lib && ownIn(r.lib)).toEqual(before);
    // a phone with no options of its own before: none again
    const none = save({}, KEY, chosen, defaultOptions(), null);
    const r2 = failed(none, KEY, overSaved(listing(null), none));
    expect(r2.lib && ownIn(r2.lib)).toBeUndefined();
    // another phone's options not kept: this Save waits on, its options shown
    const other = failed(of, "phone:b", shown);
    expect(other.ended).toBe(false);
    expect(other.of).toEqual(of);
    expect(other.lib && ownIn(other.lib)).toEqual(chosen);
  });

  it("ends elsewhere when a listing carries neither the options saved nor any of before them: the listing wins", () => {
    const other = opts({ scale: 5 });
    const r = listed(waiting(), listing(other));
    expect(r.ended).toEqual([[KEY, "elsewhere"]]);
    expect(r.of).toEqual({});
    expect(ownIn(r.lib)).toEqual(other);
  });

  it("is replaced by a later Save of the same phone: a listing of either one before it takes nothing back", () => {
    const later = opts({ scale: 4 });
    const of = save(waiting(), KEY, later, chosen, chosen);
    expect(of[KEY]?.options).toEqual(later);
    // a listing of before the first Save, and one of the first Save's: still waiting, the later Save shown
    for (const stale of [before, chosen]) {
      const r = listed(of, listing(stale));
      expect(r.ended).toEqual([]);
      expect(ownIn(r.lib)).toEqual(later);
    }
    expect(listed(of, listing(later)).ended).toEqual([[KEY, "kept"]]);
    // what the core listed before the first Save is what a failure shows again
    expect(of[KEY]?.listed).toEqual(before);
  });

  it("after the phone started or stopped, is not ended by a listing of before it, landing then; ends kept or, as last, by another", () => {
    // Save, a listing of before still on its way, Start: the listing lands after the Start and ends nothing
    const of = startedOrStopped(waiting(), KEY);
    const stale = listed(of, listing(before));
    expect(stale.ended).toEqual([]);
    expect(ownIn(stale.lib)).toEqual(chosen);
    // the listing after the start carries the options it started with: kept
    expect(listed(stale.of, listing(chosen)).ended).toEqual([[KEY, "kept"]]);
    // one that carries neither (the phone taken over in another tab, started with its own): the listing wins
    const other = opts({ scale: 6 });
    const r = listed(stale.of, listing(other));
    expect(r.ended).toEqual([[KEY, "last"]]);
    expect(ownIn(r.lib)).toEqual(other);
    // another phone's start leaves it as it was
    expect(startedOrStopped(waiting(), "phone:b")[KEY]?.last).toBe(false);
  });

  it("ends at its phone's close unasked (taken over in another tab): the listings after stand, even one of before", () => {
    const of = listed(waiting(), listing(before)).of;
    const r = takenOver(of, KEY, overSaved(listing(before), of));
    expect(r.ended).toBe(true);
    expect(r.of).toEqual({});
    expect(r.lib && ownIn(r.lib)).toEqual(before);
    // the other tab's listing, its options one of before: nothing waits to be shown over it
    expect(ownIn(listed(r.of, listing(before)).lib)).toEqual(before);
    // another phone taken over: this Save waits on
    expect(takenOver(of, "phone:b", null).of).toEqual(of);
  });

  it("ends gone when a listing no longer lists the phone", () => {
    const r = listed(waiting(), listing(null, ["phone:b"]));
    expect(r.ended).toEqual([[KEY, "gone"]]);
    expect(r.of).toEqual({});
  });
});
