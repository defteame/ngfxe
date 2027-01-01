// SPDX-License-Identifier: MPL-2.0
// Tests of how the `sound-return` scene (sound.mjs) tells from the driver's rows that a queue the sound held was out of
// its band (`outOfBand`): there a new output lets the sound wait for its queue, and no gap says why; and of what it
// keeps of the time before a wait (`beforeWait`).
import assert from "node:assert/strict";
import { test } from "node:test";

import { beforeWait, outOfBand } from "./sound.mjs";

/** 40 s of rows, 100 ms of sound every 100 ms, but for `late` ms of it that come a row later at `at`. */
const rows = (at, late) =>
  Array.from({ length: 400 }, (_, i) => i * 100).map((t) => [
    t,
    t === at ? 100 - late : t === at + 100 ? 100 + late : 100,
  ]);

test("a machine that keeps up holds its queue", () => {
  assert.equal(outOfBand(rows(0, 0), 30_000, 400), false);
});

test("a queue of 400 ms is out of its band where the sound came 120 ms late, one of 1.5 s is not", () => {
  assert.equal(outOfBand(rows(25_000, 120), 30_000, 400), true);
  assert.equal(outOfBand(rows(25_000, 60), 30_000, 400), false);
  assert.equal(outOfBand(rows(25_000, 120), 30_000, 1500), false);
  assert.equal(outOfBand(rows(25_000, 400), 30_000, 1500), true);
});

test("only the ten seconds before the wait count, and a report's age", () => {
  assert.equal(outOfBand(rows(19_600, 120), 30_000, 400), true);
  assert.equal(outOfBand(rows(19_000, 120), 30_000, 400), false);
  assert.equal(outOfBand(rows(31_000, 120), 30_000, 400), false);
});

test("a debt paid back counts too, and no rows at all are no reason", () => {
  assert.equal(outOfBand(rows(25_000, -120), 30_000, 400), true);
  assert.equal(outOfBand([], 30_000, 400), false);
});

test("a stop within one row is no reason by the rows, and the record shows it", () => {
  // half a second passes in one row, whose sound all comes before its end
  const at = (t) => (t > 25_000 ? t + 400 : t);
  const stopped = rows(0, 0).map(([t, sound]) => [at(t), t === 25_100 ? 500 : sound, 1500, 20, t === 25_100 ? 480 : 0]);
  assert.equal(outOfBand(stopped, 30_000, 1500), false);
  assert.deepEqual(beforeWait(stopped, [[30_000, 1400, 13]], 30_000), {
    rows: 102,
    gaps: [[0, 1400, 13]],
    under: 0,
    over: 0,
    within: -500,
    longest: 500,
    held: [1500, 1500],
    behind: 480,
  });
});

test("the gaps before the wait are kept by their time before it", () => {
  assert.deepEqual(
    beforeWait(
      [],
      [
        [10_000, 50, 11],
        [26_000.4, 80.2, 11],
        [30_000, 1400, 13],
      ],
      30_000,
    ),
    {
      rows: 0,
      gaps: [
        [-4000, 80, 11],
        [0, 1400, 13],
      ],
    },
  );
});
