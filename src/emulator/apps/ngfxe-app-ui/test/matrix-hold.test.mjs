// SPDX-License-Identifier: MPL-2.0
// Tests of the shot matrix's guard against a held sound (`./matrix-hold.mjs`'s `unheldCapture`) over fake pages whose
// sound holds as each case says: a hold before the capture is waited out; one that comes back between its clearing and
// the capture is read right after it, and the capture is taken again once the hold is gone; one that comes back into
// every capture, or stays, fails the state; a page with no hold is shot once, with nothing reported.
import assert from "node:assert/strict";
import { test } from "node:test";

import { HOLD_SHOWN, HOLD_TAKES, unheldCapture } from "./matrix-hold.mjs";

/** What the matrix's shot gives the guard: a state's failure (`d.lost`, which throws). */
const fail = (why) => {
  throw new Error(why);
};

/** A fake page whose sound is held where `held()` says. It answers the guard's reads (what of a hold shows,
 *  `HOLD_SHOWN`; the audio clock; the sound's state) and makes a capture 200 ms after it is asked, recording whether
 *  the hold showed in it. */
function holdPage(held) {
  const captures = [];
  const said = [];
  const shown = () => (held() ? "the sound sign held; the bar's hint: Running · Tap anywhere for sound" : null);
  return {
    captures,
    said,
    say: (line) => said.push(line),
    eval: async (expr) => {
      if (expr === HOLD_SHOWN) return shown();
      if (expr.includes("__matrixAudio")) return { state: held() ? "suspended" : "running", time: 0, shown: shown() };
      if (expr.includes("state().sound")) return { state: held() ? "suspended" : "running", held: held() };
      throw new Error(`a read the test's page does not answer: ${expr.slice(0, 60)}`);
    },
    capture: async () => {
      await new Promise((ok) => setTimeout(ok, 200));
      const c = { held: held() };
      captures.push(c);
      return c;
    },
  };
}

test("a hold that comes back between its clearing and the capture is read after the capture: taken again once gone", async () => {
  // held as the shot is asked, let go at the guard's second reading (`holdSeen`); back as the first capture is made, so
  // in it; let go again at the guard's next reading. Each change happens at a step of the guard's, not at a time: on a
  // loaded host, timed changes came late and the first capture missed the hold.
  let held = true;
  let readings = 0;
  let made = 0;
  const p = holdPage(() => held);
  const read = p.eval;
  p.eval = async (expr) => {
    if (expr.includes("__matrixAudio") && ++readings % 2 === 0) held = false;
    return read(expr);
  };
  const capture = p.capture;
  p.capture = async () => {
    if (++made === 1) held = true;
    return capture();
  };
  const kept = await unheldCapture(p, "phone__1024__finger__light", p.capture, { fail, say: p.say });
  assert.equal(kept.held, false, "the capture kept shows no hold");
  assert.deepEqual(
    p.captures.map((c) => c.held),
    [true, false],
    "the first capture, with the hold in it, let go",
  );
  assert.match(p.said.join("\n"), /^matrix: hold in the capture \{"shot":"phone__1024__finger__light","take":1,/m);
});

test("a hold that comes back into every capture fails the state in words, after its captures", async () => {
  // a hold let go at each look before a capture and back in the capture itself
  let held = false;
  let looks = 0;
  const p = holdPage(() => {
    looks++;
    if (held && looks > 2) held = false;
    return held;
  });
  const capture = async () => {
    const c = await p.capture();
    held = true;
    looks = 0;
    c.held = true;
    return c;
  };
  await assert.rejects(
    unheldCapture(p, "phone-palette-results__1024__finger__dark", capture, { fail, say: p.say }),
    (e) => {
      assert.match(e.message, new RegExp(`^the page's sound held in each of its ${String(HOLD_TAKES)} captures: `));
      return true;
    },
  );
  assert.equal(p.captures.length, HOLD_TAKES);
});

test("a hold that stays fails the state before any capture, as before", async () => {
  const p = holdPage(() => true);
  await assert.rejects(unheldCapture(p, "phone-diag__1024__finger__light", p.capture, { fail, say: p.say }), (e) => {
    assert.match(e.message, /^the page's sound held at the shot: the sound sign held/);
    return true;
  });
  assert.equal(p.captures.length, 0);
});

test("a page with no hold is shot once, nothing said", async () => {
  const p = holdPage(() => false);
  const kept = await unheldCapture(p, "phone__1024__mouse__light", p.capture, { fail, say: p.say });
  assert.deepEqual([kept.held, p.captures.length, p.said], [false, 1, []]);
});
