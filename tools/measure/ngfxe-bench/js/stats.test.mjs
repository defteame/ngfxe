// SPDX-License-Identifier: MPL-2.0
// Tests of what the bench makes of a run's numbers and reports (`./stats.mjs`).
import assert from "node:assert/strict";
import { test } from "node:test";

import { median, runLines } from "./stats.mjs";

test("the median of an even count is the mean of the middle two, and none has none", () => {
  assert.equal(median([3, 1, 2]), 2);
  assert.equal(median([4, 1, 3, 2]), 2.5);
  assert.ok(Number.isNaN(median([])));
});

test("a report with a line for each side of the MCU's code gives both", () => {
  const user = "User: 2 window(s) of 64 KiB, 10 block(s) made; 5 run(s) over 700 instruction(s), 3 hop(s)";
  const privileged = "privileged: 1 window(s) of 32 KiB, 20 block(s) made; 9 run(s) over 900 instruction(s), 4 hop(s)";
  const report = `mcuxlat   ${user}\nmcuxlat   ${privileged}\nmcuxlat   30 cold, 2 code write(s)\nmcuxlat   not tried: 1\n`;
  assert.deepEqual(runLines(report), [user, privileged]);
});

test("a report of one line for the runs gives that line, one with none its first, and no report nothing", () => {
  const runs = "10 block(s) made; 5 run(s) over 700 instruction(s)";
  assert.deepEqual(runLines(`mcuxlat   ${runs}\r\nmcuxlat   not tried: 1\r\n`), [runs]);
  assert.deepEqual(runLines("mcuxlat   the core is held\nmcuxlat   more"), ["the core is held"]);
  assert.deepEqual(runLines(""), []);
  assert.deepEqual(runLines(undefined), []);
});
