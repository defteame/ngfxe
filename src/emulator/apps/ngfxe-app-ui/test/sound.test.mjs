// SPDX-License-Identifier: MPL-2.0
// Tests of how the `sound-return` scene (sound.mjs) tells from the driver's rows that a queue the sound held was out of
// its band (`outOfBand`): there a new output lets the sound wait for its queue, and no gap says why.
import assert from "node:assert/strict";
import { test } from "node:test";

import { outOfBand } from "./sound.mjs";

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
