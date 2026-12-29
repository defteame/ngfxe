// SPDX-License-Identifier: MPL-2.0
// How a device is held: the ways a hand holds one, what says nothing, and that nothing but a device that stays another
// way is taken for it.

import { describe, expect, it } from "vitest";

import { downOf } from "./gravity";
import { GAP_MS, holdOn, QUIET_MS, STAND_MS, turnStep, wayOf, type Down, type Hold } from "./turn";

/** Down for a device turned by `lean` degrees in the plane of its glass (90: its top to the left) and leaned back by
 *  `tilt` from standing. */
function held(lean: number, tilt: number): Down {
  const [l, t] = [(lean * Math.PI) / 180, (tilt * Math.PI) / 180];
  return { x: -Math.sin(l) * Math.cos(t), y: -Math.cos(l) * Math.cos(t), z: -Math.sin(t) };
}

/** The holds of a device moved so, a reading every sixtieth of a second for `ms`, no finger on it. */
function moved(start: Hold, path: (at: number) => Down, ms: number, from = 0): { hold: Hold; turns: number[] } {
  let hold = start;
  const turns: number[] = [];
  for (let at = from; at <= from + ms; at += 1000 / 60) {
    const next = turnStep(hold, path(at - from), at, -Infinity);
    if (next.way !== hold.way) turns.push(Math.round(at - from));
    hold = next;
  }
  return { hold, turns };
}

/** On the usual side, read for a while. */
const lying = () => moved(holdOn(90), () => held(90, 40), 1000).hold;

describe("the way a device is held", () => {
  it("is by the edge that is up, also leaned back as in a hand", () => {
    expect([held(90, 0), held(90, 60), held(60, 30), held(120, 10)].map(wayOf)).toEqual([90, 90, 90, 90]);
    expect([held(-90, 0), held(-90, 60), held(-60, 30)].map(wayOf)).toEqual([-90, -90, -90]);
    expect([held(0, 0), held(0, 60), held(30, 30), held(-34, 10)].map(wayOf)).toEqual([0, 0, 0, 0]);
  });

  it("is none flat on a table, on its head, between two, or over somebody on their back", () => {
    for (const at of [held(90, 80), held(0, 80), held(180, 40), held(45, 10), held(-50, 10), held(90, -40)])
      expect(wayOf(at)).toBeNull();
  });

  it("is read of the sensor's angles where they jump, past the vertical", () => {
    const at = (beta: number, gamma: number) => {
      const down = downOf({ beta, gamma });
      return down === null ? null : wayOf(down);
    };
    expect([at(0, -90), at(0, 90), at(0, -40), at(10, 40), at(60, 0)]).toEqual([90, -90, 90, -90, 0]);
    expect([at(180, 80), at(-180, -80)]).toEqual([90, -90]);
    expect(downOf({ beta: null, gamma: 0 })).toBeNull();
  });
});

describe("a device in a hand", () => {
  it("is held another way once it has been so for a moment", () => {
    for (const to of [-90, 0]) {
      const { hold, turns } = moved(lying(), () => held(to, 40), 3000, 1000);
      expect(turns).toHaveLength(1);
      expect(turns[0]).toBeGreaterThanOrEqual(STAND_MS);
      expect(turns[0]).toBeLessThan(STAND_MS + 200);
      // stood up, it keeps the side it was on
      expect([hold.way, hold.side]).toEqual([to, to === 0 ? 90 : to]);
    }
  });

  it("goes by the very first reading at once", () => {
    expect(turnStep(holdOn(90), held(-90, 40), 5000, -Infinity)).toMatchObject({ way: -90, side: -90 });
    // the one after it is no first one
    const second = turnStep(turnStep(holdOn(90), held(0, 40), 5000, -Infinity), held(-90, 40), 5016, -Infinity);
    expect([second.way, second.side]).toEqual([0, 90]);
  });

  it("stays as it was for all that is no other way", () => {
    const still: Record<string, (at: number) => Down> = {
      "a flick of 0.3 s": (at) => held(at > 1000 && at < 1300 ? -90 : 90, 40),
      "flat on a table, turned round twice": (at) => held(90 + at * 0.012, 88),
      "nearly flat, rocked": (at) => held(90 + 60 * Math.sin(at / 1000), 78 + 10 * Math.sin(at / 333)),
      "in a walking hand": (at) => held(90 + 20 * Math.sin(at / 80), 45 + 15 * Math.sin(at / 80 + 1)),
      "with somebody lying on their side": () => held(180, 10),
      "over somebody on their back": () => held(-90, -50),
    };
    for (const [how, path] of Object.entries(still)) expect(moved(lying(), path, 60_000, 1000).turns, how).toEqual([]);
  });

  it("forgets what it read before a gap", () => {
    // on its other side for almost long enough, then nothing for a while
    const almost = moved(lying(), () => held(-90, 40), STAND_MS, 1000).hold;
    expect([almost.way, almost.other?.way]).toEqual([90, -90]);
    const after = almost.read + GAP_MS + 1;
    expect(turnStep(almost, held(-90, 40), after, -Infinity)).toMatchObject({
      way: 90,
      other: { way: -90, since: after },
    });
  });

  it("waits while a finger is on the glass, and for a while after the last one has left", () => {
    let hold = lying();
    for (let at = 1000; at <= 4000; at += 16) hold = turnStep(hold, held(-90, 40), at, at);
    expect(hold.way).toBe(90);
    expect(turnStep(hold, held(-90, 40), 4010, 4010 - QUIET_MS + 1).way).toBe(90);
    expect(turnStep(hold, held(-90, 40), 4010, 4010 - QUIET_MS).way).toBe(-90);
  });
});
