// SPDX-License-Identifier: MPL-2.0
// A pointer's path on the navigation key to the keys it presses, each at its time: every case is a table of steps (a
// time in milliseconds, and where the pointer is from where it came down), and the whole of what comes out is compared,
// so a press too many shows as much as one missing.

import { describe, expect, it } from "vitest";

import {
  BACK_PX,
  BESIDE_HOLD_MS,
  directionAt,
  GO_PX,
  MIDDLE_HOLD_MS,
  Rock,
  STILL_PX,
  TURN_DEG,
  type RockStart,
} from "./rock";

const KEYS = { up: 1, down: 2, left: 3, right: 4 };
const MIDDLE = 5;
const NAMES = ["", "up", "down", "left", "right", "middle"];

/** A clock the test moves. */
class TestClock {
  now = 0;
  #next = 1;
  readonly #due = new Map<number, { at: number; f: () => void }>();
  set(f: () => void, ms: number): unknown {
    const id = this.#next++;
    this.#due.set(id, { at: this.now + ms, f });
    return id;
  }
  clear(id: unknown): void {
    this.#due.delete(id as number);
  }
  to(at: number): void {
    for (;;) {
      const next = [...this.#due].filter(([, d]) => d.at <= at).sort((a, b) => a[1].at - b[1].at)[0];
      if (next === undefined) break;
      this.#due.delete(next[0]);
      this.now = next[1].at;
      next[1].f();
    }
    this.now = at;
  }
  get waiting(): number {
    return this.#due.size;
  }
}

/** A step: at `ms`, the pointer `x`, `y` from where it came down (`up`: it lifts there; `lost`: it is lost). */
type Step = readonly [ms: number, x: number, y: number, end?: "up" | "lost"];

/** What a path presses: `120 hold up`, `150 release`, `200 tap middle`. */
function path(start: Pick<RockStart, "key" | "wait">, steps: readonly Step[], until = 5000): string[] {
  const clock = new TestClock();
  const out: string[] = [];
  const say = (what: string) => out.push(`${String(clock.now)} ${what}`);
  const [x0, y0] = [200, 300];
  const rock = new Rock(
    KEYS,
    { x: x0, y: y0, ...start },
    {
      hold: (k) => say(`hold ${NAMES[k] ?? ""}`),
      release: () => say("release"),
      tap: (k) => say(`tap ${NAMES[k] ?? ""}`),
    },
    clock,
  );
  for (const [ms, x, y, end] of steps) {
    clock.to(ms);
    if (end === "up") rock.up(x0 + x, y0 + y);
    else if (end === "lost") rock.cancel();
    else rock.move(x0 + x, y0 + y);
  }
  const ended = steps.some(([, , , end]) => end !== undefined);
  clock.to(until);
  // nothing waits, and nothing more comes, once the pointer is gone
  if (ended) expect(clock.waiting).toBe(0);
  return out;
}

/** Down on the middle key, on a direction held at once, on a direction beside a small stick's middle, and in the middle
 *  of a key with no middle key. */
const middle = { key: MIDDLE, wait: MIDDLE_HOLD_MS };
const on = (d: keyof typeof KEYS) => ({ key: KEYS[d], wait: 0 });
const beside = (d: keyof typeof KEYS) => ({ key: KEYS[d], wait: BESIDE_HOLD_MS });
const nothing = { key: null, wait: 0 };

describe("a pointer on the navigation key", () => {
  it("has the distances and times the rules say", () => {
    expect([GO_PX, BACK_PX, STILL_PX, TURN_DEG]).toEqual([12, 7, 4, 10]);
    expect([MIDDLE_HOLD_MS, BESIDE_HOLD_MS]).toEqual([400, 150]);
  });

  it.each<[string, Pick<RockStart, "key" | "wait">, readonly Step[], string[]]>([
    // the middle key
    ["a tap on the middle presses it as it lifts", middle, [[80, 0, 0, "up"]], ["80 tap middle"]],
    [
      "a tap that wanders a little is a tap",
      middle,
      [
        [40, 6, 6],
        [90, 8, 7, "up"],
      ],
      ["90 tap middle"],
    ],
    ["a finger still on the middle holds it", middle, [[900, 0, 0, "up"]], ["400 hold middle", "900 release"]],
    [
      "a finger that trembles is still",
      middle,
      [
        [100, 2, 1],
        [200, 0, 3],
        [300, -1, 1],
        [700, 0, 0, "up"],
      ],
      ["400 hold middle", "700 release"],
    ],
    [
      "one that creeps waits anew",
      middle,
      [
        [300, 5, 0],
        [600, 9, 2],
        [1100, 9, 2, "up"],
      ],
      ["1000 hold middle", "1100 release"],
    ],
    // a rock
    [
      "a rock before the hold time holds its direction, never the middle",
      middle,
      [
        [60, 0, -8],
        [80, 0, -12],
        [90, 0, -40],
        [900, 0, -40, "up"],
      ],
      ["80 hold up", "900 release"],
    ],
    [
      "a rock after the hold time lets the middle go first",
      middle,
      [
        [500, 13, 0],
        [600, 13, 0, "up"],
      ],
      ["400 hold middle", "500 release", "500 hold right", "600 release"],
    ],
    ["a flick is its direction, not a tap", middle, [[30, -25, 3, "up"]], ["30 hold left", "30 release"]],
    [
      "from one direction to the next without lifting",
      middle,
      [
        [50, 0, -30],
        [100, 30, -30],
        [120, 30, -5],
        [200, 0, 30],
        [250, -30, 0],
        [300, -30, 0, "up"],
      ],
      [
        "50 hold up",
        "120 release",
        "120 hold right",
        "200 release",
        "200 hold down",
        "250 release",
        "250 hold left",
        "300 release",
      ],
    ],
    [
      "back near the start lets go, and rests without pressing the middle",
      middle,
      [
        [50, 0, -30],
        [100, 0, -8],
        [110, 0, -6],
        [2000, 0, 0],
        [2100, 0, 0, "up"],
      ],
      ["50 hold up", "110 release"],
    ],
    [
      "rocked twice the same way without lifting",
      middle,
      [
        [50, 0, 20],
        [90, 0, 3],
        [130, 0, 11],
        [140, 0, 20],
        [200, 0, 20, "up"],
      ],
      ["50 hold down", "90 release", "140 hold down", "200 release"],
    ],
    [
      "off the key and off the phone it holds on",
      middle,
      [
        [50, 0, 20],
        [90, 5, 400],
        [3000, -100, 900],
        [3100, -100, 900, "up"],
      ],
      ["50 hold down", "3100 release"],
    ],
    // a direction
    ["a tap on a direction presses it at once", on("up"), [[70, 0, 0, "up"]], ["0 hold up", "70 release"]],
    [
      "a finger that came down on a direction and wanders inside 7 px keeps it",
      on("up"),
      [
        [50, 0, 7],
        [90, 7, 0],
        [130, -5, 4],
        [170, 0, -7],
        [4000, 4, 5],
        [4100, 0, 6, "up"],
      ],
      ["0 hold up", "4100 release"],
    ],
    [
      "it lets go only once it has left inwards, and comes back out to press again",
      on("up"),
      [
        [50, 0, 11],
        [60, 0, 12],
        [200, 0, 5],
        [220, 0, 0],
        [300, 0, 0, "up"],
      ],
      ["0 hold up", "60 release", "220 hold up", "300 release"],
    ],
    [
      "down on up, straight to down: up, let go, down, with nothing between",
      on("up"),
      [
        [20, 0, 6],
        [40, 0, 14],
        [50, 0, 20],
        [60, 0, 30],
        [80, 0, 60],
        [500, 0, 60, "up"],
      ],
      ["0 hold up", "40 release", "60 hold down", "500 release"],
    ],
    [
      "the same in one leap of a slow page",
      on("up"),
      [
        [20, 0, 60],
        [500, 0, 60, "up"],
      ],
      ["0 hold up", "20 release", "20 hold down", "500 release"],
    ],
    [
      "round a pad from up to right",
      on("up"),
      [
        [30, 15, 5],
        [60, 30, 15],
        [90, 35, 30],
        [120, 35, 30, "up"],
      ],
      ["0 hold up", "30 release", "30 hold right", "120 release"],
    ],
    [
      "further out on its own direction it holds on",
      on("left"),
      [
        [30, -40, 0],
        [60, -80, 20],
        [900, -80, 20, "up"],
      ],
      ["0 hold left", "900 release"],
    ],
    // beside a small stick's middle
    ["a tap beside the middle is its direction's, as it lifts", beside("up"), [[90, 0, 0, "up"]], ["90 tap up"]],
    ["a finger still there holds it", beside("up"), [[600, 0, 0, "up"]], ["150 hold up", "600 release"]],
    [
      "a rock from beside the middle presses only where it goes, at once",
      beside("up"),
      [
        [30, 0, 6],
        [40, 0, 12],
        [600, 0, 40],
        [700, 0, 40, "up"],
      ],
      ["40 hold down", "700 release"],
    ],
    [
      "a rock the way it came down on is one press",
      beside("up"),
      [
        [40, 0, -13],
        [700, 0, -30, "up"],
      ],
      ["40 hold up", "700 release"],
    ],
    // a key with no middle key
    ["a tap in the middle of a key without one presses nothing", nothing, [[90, 2, 1, "up"]], []],
    ["nor does a finger that stays", nothing, [[3000, 1, 1, "up"]], []],
    [
      "it rocks from there",
      nothing,
      [
        [50, 13, 2],
        [90, 13, 2, "up"],
      ],
      ["50 hold right", "90 release"],
    ],
    // lost
    [
      "lost while it holds",
      middle,
      [
        [50, 0, 20],
        [90, 0, 0, "lost"],
        [100, 30, 0],
        [200, 0, 0, "up"],
      ],
      ["50 hold down", "90 release"],
    ],
    [
      "lost while it waits",
      middle,
      [
        [90, 0, 0, "lost"],
        [1000, 0, 0, "up"],
      ],
      [],
    ],
    [
      "lost while it waits beside the middle",
      beside("up"),
      [
        [90, 0, 0, "lost"],
        [1000, 30, 0, "up"],
      ],
      [],
    ],
  ])("%s", (_, start, steps, out) => {
    expect(path(start, steps)).toEqual(out);
  });

  it("circles round the middle: the four directions in turn, one at a time, each once a round", () => {
    // three rounds at 40 px, a step every 5 degrees and 10 ms, from right through down
    const steps: Step[] = [];
    for (let i = 0; i <= 3 * 72; i++) {
      const a = (i * 5 * Math.PI) / 180;
      steps.push([10 + i * 10, 40 * Math.cos(a), 40 * Math.sin(a)]);
    }
    steps.push([3000, 40, 0, "up"]);
    const out = path(middle, steps).map((l) => l.replace(/^\d+ /, ""));
    const round = ["hold right", "release", "hold down", "release", "hold left", "release", "hold up", "release"];
    expect(out).toEqual([...round, ...round, ...round, "hold right", "release"]);
  });

  it("doesn't flicker where a finger trembles on a diagonal or at a distance's edge", () => {
    const tremble = (at: (i: number) => readonly [number, number]) => {
      const steps: Step[] = Array.from({ length: 100 }, (_, i) => [20 + i * 10, ...at(i)] as const);
      return path(middle, [[10, 0, -30], ...steps, [2000, 0, -30, "up"]]);
    };
    // 40 to 50 degrees and back
    const about = (deg: number, i: number) => {
      const a = ((deg + (i % 2 === 0 ? 5 : -5)) * Math.PI) / 180;
      return [30 * Math.sin(a), -30 * Math.cos(a)] as const;
    };
    expect(tremble((i) => about(45, i))).toEqual(["10 hold up", "2000 release"]);
    // 8 to 13 px out
    expect(tremble((i) => [0, i % 2 === 0 ? -8 : -13])).toEqual(["10 hold up", "2000 release"]);
  });

  it("holds one key at a time and lets each go once, whatever the path", () => {
    // paths of a fixed sequence of numbers (a linear congruential generator), a thousand of them
    let seed = 1;
    const next = (n: number) => {
      seed = (seed * 48271) % 2147483647;
      return seed % n;
    };
    const starts = [middle, on("up"), on("left"), beside("right"), nothing];
    for (let run = 0; run < 1000; run++) {
      const steps: Step[] = [];
      let ms = 0;
      for (let i = 0; i < 20; i++) steps.push([(ms += next(200)), next(100) - 50, next(100) - 50]);
      steps.push([ms + 10, next(100) - 50, next(100) - 50, next(2) === 0 ? "up" : "lost"]);
      let held = 0;
      for (const l of path(starts[run % starts.length] ?? middle, steps, 100_000)) {
        if (l.includes(" hold ")) held++;
        if (l.endsWith("release")) held--;
        expect(held === 0 || held === 1).toBe(true);
      }
      expect(held).toBe(0);
    }
  });
});

describe("the direction a finger pushes to", () => {
  it("is the nearest of the four from 12 px, and the one held until 10 degrees past the diagonal or within 7 px", () => {
    const at = (deg: number, far: number, now: Parameters<typeof directionAt>[2]) => {
      const a = (deg * Math.PI) / 180;
      return directionAt(far * Math.cos(a), far * Math.sin(a), now);
    };
    expect([0, 44, 46, 90, 134, 136, 180, 224, 226, 270, 314, 316].map((d) => at(d, 20, null))).toEqual([
      "right",
      "right",
      "down",
      "down",
      "down",
      "left",
      "left",
      "left",
      "up",
      "up",
      "up",
      "right",
    ]);
    expect([at(0, 11.9, null), at(0, 12.1, null)]).toEqual([null, "right"]);
    expect([at(54, 20, "right"), at(56, 20, "right")]).toEqual(["right", "down"]);
    expect([at(0, 7.1, "right"), at(0, 6.9, "right")]).toEqual(["right", null]);
    // between the two distances another direction isn't taken: the held one is let go
    expect(at(90, 9, "right")).toBeNull();
  });
});
