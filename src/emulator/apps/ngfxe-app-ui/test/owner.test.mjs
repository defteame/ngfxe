// SPDX-License-Identifier: MPL-2.0
// Tests of the take-over scene's steady stretch (owner.mjs): a look at the folder counts only where B's commit counter
// read 0 on both sides of it, and the counter moving ends the looks (`steadySample`); the verdict needs `STEADY_FLOOR`
// looks and fails where one found the folder changed (`steadyVerdict`); a failing stretch says what changed: each file
// a write by A changed or made, at each of its first changed looks, with A as it saw itself then (`folderChanges`,
// `changedLook`, `changesShown`). Every state the folder has while an Export runs is kept, the first and the last read
// included (`statesOf`). A failed wait for an Export's zip says what the page had then (`zipWait`).
import assert from "node:assert/strict";
import { test } from "node:test";

import {
  CHANGES_SHOWN,
  changedLook,
  changesShown,
  folderChanges,
  statesOf,
  STEADY_FLOOR,
  steadySample,
  steadyVerdict,
  zipWait,
} from "./owner.mjs";

test("a look that straddles B's first commit is not counted, and ends the looks", () => {
  // 0 before, 1 after: B's own first commit came during the look (die.j0 grew by its record), neither A's write nor a
  // pass, whatever the look found
  assert.equal(steadySample(0, 1, false), null);
  assert.equal(steadySample(0, 1, true), null);
  // B committed before the look
  assert.equal(steadySample(1, 1, true), null);
});

test("a look between two reads of 0 that found the folder changed is counted: A wrote", () => {
  assert.equal(steadySample(0, 0, false), false);
  const samples = [...Array(STEADY_FLOOR + 3).fill(true), false];
  const v = steadyVerdict(samples);
  assert.equal(v.ok, false);
  assert.equal(v.words, `1 of ${samples.length} looks found the folder changed: A wrote`);
  // and the folder as B left it at every look, over the floor: A wrote nothing
  assert.deepEqual(steadyVerdict(Array(STEADY_FLOOR).fill(true)), {
    ok: true,
    words: `${STEADY_FLOOR} looks, the folder as B left it`,
  });
});

test("fewer looks than the floor show nothing of A: the verdict fails, saying so", () => {
  assert.deepEqual(steadyVerdict([]), {
    ok: false,
    words: `only 0 looks before B's first commit, ${STEADY_FLOOR} at least: nothing shown`,
  });
  assert.equal(steadyVerdict(Array(STEADY_FLOOR - 1).fill(true)).ok, false);
});

/** A phone folder's readings at B's start: the die, the journal's first file, no second one yet, the clock. */
const AT_B = {
  "media/upp.nor": { size: 8388608, at: 1000 },
  "die.j0": { size: 4096, at: 1000 },
  "die.j1": null,
  "rtc.txt": { size: 20, at: 1000 },
};

/** The same folder at a look after a write by A: the journal grown, its second file made, a file of its own made. */
const A_WROTE = {
  ...AT_B,
  "die.j0": { size: 8192, at: 2000 },
  "die.j1": { size: 512, at: 2000 },
  "media/upp.nor.part": { size: 64, at: 2000 },
};

test("a write by A is named: each file it changed or made, with both readings", () => {
  // the verdict alone says that A wrote, and nothing of what
  const words = steadyVerdict([...Array(STEADY_FLOOR).fill(true), false]).words;
  assert.ok(!words.includes("die.j0") && !words.includes("die.j1"), words);
  // the change names the journal grown, its second file made and a file the kept files' list does not have
  assert.deepEqual(folderChanges(AT_B, A_WROTE), {
    "die.j0": { at_b: { size: 4096, at: 1000 }, now: { size: 8192, at: 2000 } },
    "die.j1": { at_b: null, now: { size: 512, at: 2000 } },
    "media/upp.nor.part": { at_b: null, now: { size: 64, at: 2000 } },
  });
  // a file gone is named as well; readings alike name none
  const gone = Object.fromEntries(Object.entries(AT_B).filter(([path]) => path !== "rtc.txt"));
  assert.deepEqual(folderChanges(AT_B, gone), { "rtc.txt": { at_b: { size: 20, at: 1000 }, now: null } });
  assert.deepEqual(folderChanges(AT_B, structuredClone(AT_B)), {});
});

test("a changed look says when it was, B's commits, what changed and what A saw of itself", () => {
  const a = { said_taken_over: 0, phone_open: true, phone_state: "running" };
  assert.deepEqual(changedLook({ look: 4, ms: 2150, commits: 0, atB: AT_B, now: A_WROTE, a }), {
    look: 4,
    ms_after_take_over: 2150,
    b_commits: 0,
    changed: folderChanges(AT_B, A_WROTE),
    a,
  });
});

test("the result says the changed looks only where there were some: a passing stretch's result is as it was", () => {
  assert.deepEqual(changesShown([]), {});
  const look = changedLook({ look: 1, ms: 600, commits: 0, atB: AT_B, now: A_WROTE, a: {} });
  assert.deepEqual(changesShown([look]), { steady_changes: [look] });
  assert.ok(CHANGES_SHOWN >= 1);
});

/** A fake page as the scenes drive it: its `eval` answers from `answers` by the expression's words (null for one that
 *  never answers) and counts what it was asked. */
function fakePage(answers) {
  const asked = [];
  return {
    asked,
    eval(expr) {
      asked.push(expr);
      const hit = Object.entries(answers).find(([k]) => expr.includes(k));
      if (!hit) return Promise.reject(new Error(`no answer for ${expr}`));
      return hit[1] === null ? new Promise(() => undefined) : Promise.resolve(hit[1]);
    },
  };
}

test("each state the folder has while an Export runs is kept once, from before it to after it", async () => {
  // B commits while the Export runs: the state it read is the folder's first, a later one or the last
  const reads = ["one", "one", "two", "three"];
  let read = 0;
  const states = await statesOf(async () => reads[Math.min(read++, reads.length - 1)]);
  assert.equal(read, 1, "the first read is over before the Export begins");
  while (read < 3) await new Promise((ok) => setTimeout(ok, 20));
  assert.deepEqual(await states(), ["one", "two", "three"]);
  // no reading goes on once they are given
  const after = read;
  await new Promise((ok) => setTimeout(ok, 300));
  assert.equal(read, after);
});

test("a folder that cannot be read while an Export runs fails the scene, once its states are asked for", async () => {
  let read = 0;
  const states = await statesOf(async () => {
    if (read++ > 0) throw new Error("the folder is gone");
    return "one";
  });
  await new Promise((ok) => setTimeout(ok, 300));
  await assert.rejects(states(), /the folder is gone/);
});

test("an Export's zip that comes is its file, and nothing of the page is read", async () => {
  const p = fakePage({});
  const dl = { wait: async (suffix) => `/tmp/dl/phone${suffix}` };
  assert.equal(await zipWait(p, dl, []), "/tmp/dl/phone.zip");
  assert.deepEqual(p.asked, []);
});

test("an Export's zip that never comes says the page's notices, its menu, its errors and its last state", async () => {
  const p = fakePage({
    __said: ["Export: listing the phone's files did not answer in 30 s: nothing exported"],
    menuitem: ["Start", "Export phone instance"],
    __ngfxe: { route: "home", phase: "ready" },
  });
  const dl = {
    wait: async () => {
      throw new Error("timed out waiting for a .zip download: none of that name waiting (begun: none)");
    },
  };
  const e = await zipWait(p, dl, ["TypeError: x is undefined"]).then(
    () => null,
    (x) => x,
  );
  assert.ok(e instanceof Error);
  const m = e.message;
  // the wait's own words first, then each fact
  assert.ok(m.startsWith("timed out waiting for a .zip download: none of that name waiting (begun: none); "), m);
  assert.ok(m.includes(`toasts ["Export: listing the phone's files did not answer in 30 s: nothing exported"]`), m);
  assert.ok(m.includes(`menu ["Start","Export phone instance"]`), m);
  assert.ok(m.includes(`errors ["TypeError: x is undefined"]`), m);
  assert.ok(m.includes(`state {"route":"home","phase":"ready"}`), m);
});

test("a page that answers nothing still lets the zip's wait fail, in words, each read cut short", async () => {
  const p = fakePage({ __said: null, menuitem: null, __ngfxe: null });
  const dl = {
    wait: async () => {
      throw new Error("timed out waiting for a .zip download");
    },
  };
  const e = await zipWait(p, dl, [], { factMs: 20 }).then(
    () => null,
    (x) => x,
  );
  assert.ok(e instanceof Error);
  assert.ok(e.message.includes('toasts "no answer in 20 ms"'), e.message);
  assert.ok(e.message.includes('menu "no answer in 20 ms"'), e.message);
  assert.ok(e.message.includes('state "no answer in 20 ms"'), e.message);
  assert.equal(p.asked.length, 3);
});
