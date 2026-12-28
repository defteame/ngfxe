// SPDX-License-Identifier: MPL-2.0
// Tests of how the `fast-start` scene (fast-start.mjs) reads a start: what is heard of it in the samples its page played, and
// from the driver's rows the phone's pace, and which of them are the start's own.
import assert from "node:assert/strict";
import { test } from "node:test";

import { hear, heardAs, lastStart, madeOf, paceOf, soundsOf, sumOf } from "./fast-start.mjs";

/** Rows of a tenth of a second of the clock, the phone `pace(t)` times as fast, loud where `loud(phone's ms)`. */
function rows(count, pace, loud) {
  const out = [];
  for (let i = 0, g = 0; i < count; i++) {
    out.push([i * 100, g, loud(g) ? 900 : 3]);
    g += 100 * pace(i * 100);
  }
  return out;
}

const MARKS = { heard: 0.001, quiet: 0.5 };

/** The sounds heard of `parts`, each `[level, ms]`, at a thousand samples a second, looked at 100 at a time. */
function soundsIn(...parts) {
  const s = { heard: [] };
  const o = { quiet: Infinity, sound: null };
  const samples = parts.flatMap(([level, ms]) => Array(ms).fill(level));
  for (let i = 0; i < samples.length; i += 100) hear(s, o, samples.slice(i, i + 100), 1000, MARKS);
  return s.heard;
}
/** What is heard of them all, a start of which the phone made one sound. */
const heardOf = (...parts) => sumOf(soundsIn(...parts), 1);
const TUNE = [
  [0, 700],
  [-0.2, 1000],
  [0, 300],
  [0.2, 1700],
  [0, 900],
];
/** How long the phone made it, as the rows say it. */
const MADE = { least: 2900, most: 3100 };

test("a sound lasts from its first sample to its last, its rests with it", () => {
  assert.deepEqual(soundsIn(...TUNE), [{ rest: 0, lasted: 3000, played: 2700 }]);
  // half a second and more of quiet is between two sounds, what is faint is not quiet
  assert.deepEqual(soundsIn([0.2, 150], [0.0009, 501], [0.2, 50]), [
    { rest: 0, lasted: 150, played: 150 },
    { rest: 501, lasted: 50, played: 50 },
  ]);
  assert.deepEqual(soundsIn([0.2, 150], [0, 400], [0.005, 100], [0, 400], [0.2, 50]), [
    { rest: 0, lasted: 1100, played: 300 },
  ]);
});

test("the quiet between two sounds counts as a gap where the phone made one", () => {
  const heard = soundsIn([0.2, 150], [0, 900], [0.2, 50], [0, 600], [0.2, 100]);
  assert.deepEqual(sumOf(heard, 3), { lasted: 300, played: 300 });
  assert.deepEqual(sumOf(heard, 2), { lasted: 900, played: 300 });
  assert.deepEqual(sumOf(heard, 1), { lasted: 1800, played: 300 });
  // a peak that just reaches the mark is no sound
  const sound = { rest: 0, lasted: 90, played: 80 };
  const peak = { rest: 700, lasted: 0.1, played: 0.02 };
  assert.deepEqual(soundsOf([sound, peak]), [sound]);
  assert.deepEqual(sumOf([sound, peak], 1), { lasted: 90, played: 80 });
});

test("a gap makes a sound longer, a missing part shorter, and either is not as ever", () => {
  const own = heardOf(...TUNE);
  const ever = [own, own];
  assert.deepEqual(heardAs(own, ever, own, MADE), { played: true, lasted: true });
  const gap = heardOf(...TUNE.slice(0, 3), [0.2, 700], [0, 60], [0.2, 1000]);
  assert.deepEqual(heardAs(gap, ever, own, MADE), { played: true, lasted: false });
  const cut = heardOf(...TUNE.slice(0, 3), [0.2, 1640]);
  assert.deepEqual(heardAs(cut, ever, own, MADE), { played: false, lasted: false });
  // a gap as long as the part that is missing hides nothing
  const both = heardOf(...TUNE.slice(0, 3), [0.2, 700], [0, 60], [0.2, 940]);
  assert.deepEqual(heardAs(both, ever, own, MADE), { played: false, lasted: true });
  // nor is a gap so long that it makes two sounds of one
  const two = heardOf(...TUNE.slice(0, 3), [0.2, 700], [0, 600], [0.2, 1000]);
  assert.deepEqual(heardAs(two, ever, own, MADE), { played: true, lasted: false });
  // and a phone that makes no sound proves nothing
  const none = heardOf([0, 900]);
  assert.equal(heardAs(none, ever, own, MADE).played, false);
  assert.equal(heardAs(none, [none, none], none, { least: 0, most: 0 }).played, false);
});

test("a computer slower than the phone has gaps in the starts as ever, and one without them is no shorter", () => {
  const own = heardOf(...TUNE);
  const gap = heardOf(...TUNE.slice(0, 3), [0.2, 700], [0, 60], [0.2, 1000]);
  assert.equal(heardAs(gap, [own, gap], own, MADE).lasted, true);
  assert.equal(heardAs(own, [gap, gap], own, MADE).lasted, true);
  // but one that is shorter than any at the phone's own speed is
  assert.equal(heardAs(own, [gap, gap], gap, MADE).lasted, false);
  // a gap of its own is none of that computer's, unless it is slower than the phone
  const torn = heardOf([-0.2, 100], [0, 1500], ...TUNE.slice(1));
  const late = heardOf(...TUNE.slice(0, 3), [0.2, 700], [0, 300], [0.2, 1000]);
  assert.equal(heardAs(late, [torn, torn], torn, MADE).lasted, false);
  assert.equal(heardAs(late, [torn, torn], torn, MADE, true).lasted, true);
  // where all of them have gaps, by their length or by how they differ, one as long as the phone made it is whole
  assert.equal(
    heardAs(own, [gap, heardOf(...TUNE.slice(0, 3), [0.2, 700], [0, 100], [0.2, 1000])], gap, MADE).lasted,
    true,
  );
  const wide = heardOf(...TUNE.slice(0, 3), [0.2, 700], [0, 400], [0.2, 1000]);
  assert.equal(heardAs(own, [wide, wide], wide, MADE).lasted, true);
  // and a shorter one isn't
  const short = heardOf(...TUNE.slice(0, 2), [0, 100], [0.2, 1700]);
  assert.equal(heardAs(short, [wide, wide], wide, MADE).lasted, false);
  // one is whole too that has the beginning those lack; one that lacks it as only one of them does has too little
  const begun = heardOf(...TUNE.slice(1));
  const less = heardOf([0.2, 960], ...TUNE.slice(2));
  assert.equal(heardAs(begun, [less, less], begun, MADE).played, true);
  assert.equal(heardAs(less, [begun, less], begun, MADE).played, false);
});

test("the rows say how many sounds the phone made and how long, to a row at each end", () => {
  const start = rows(
    40,
    () => 1,
    (g) => (g >= 500 && g < 1000) || (g >= 1200 && g < 1300) || (g >= 2500 && g < 3000),
  );
  assert.deepEqual(madeOf(start), { sounds: 2, least: 600 + 300, most: 800 + 500 });
  assert.deepEqual(madeOf([]), { sounds: 0, least: 0, most: 0 });
  // a peak by itself is no sound
  assert.deepEqual(madeOf(start.map(([t, g, l]) => [t, g, g === 3700 ? 41 : l])), madeOf(start));
  // a message's sound after the tune is not the start's
  assert.deepEqual(madeOf([...start, [30_000, 27_000, 3], [30_100, 27_100, 900], [30_200, 27_200, 3]]), madeOf(start));
});

test("the pace is the phone's time by the clock's", () => {
  assert.equal(
    paceOf(
      rows(
        10,
        () => 1,
        () => false,
      ),
    ),
    1,
  );
  assert.equal(
    paceOf(
      rows(
        10,
        () => 3,
        () => false,
      ),
    ),
    3,
  );
});

test("the rows of the start before are left out", () => {
  const before = rows(
    5,
    () => 1,
    () => false,
  ).map(([t, g, l]) => [t, g + 40_000, l]);
  const own = rows(
    5,
    () => 1,
    () => false,
  ).map(([t, g, l]) => [t + 9000, g, l]);
  assert.deepEqual(lastStart([...before, ...own]), own);
  assert.deepEqual(lastStart(own), own);
});
