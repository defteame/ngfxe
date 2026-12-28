// SPDX-License-Identifier: MPL-2.0
// Tests of `./drive.mjs`, over fake pages (no browser) whose reads answer what each case says:
// - `untilDrawn`: done as soon as the page says so; a slow page waited for; one that draws its frames and is not done
//   fails after them, saying the frames, the seconds and its last words; one that draws nothing fails at the backstop;
//   a hidden tab's frames are not counted, and its failure says so;
// - `afterPress` and `lostTo`: a card's menu closed after its item's press is chosen, reopened once after a blur, a
//   failure after a second blur or without one; what took the focus, in words;
// - `clockSaid`: frozen from the start only after a second of running, not started yet, moving, stopped while running
//   or by its state;
// - `soundStart`, `keptRunning`, `ranFromStart`: a sound that ran from the start; restarts of a clock that stood still
//   pass up to `STILL_CLOCK_RESTARTS`, whichever way; one more, or a stop once the clock had moved, is a fault; a closed
//   context's windows and an older context's never count;
// - `middleShape`, `otherShape`, `sameShape`, `changedShape`: the idle screen dimmed or with its bars moved is the same
//   shape, a note or a menu over it another, a small icon the same, a flat picture none; an icon on a screen a change;
//   `spreadAt`, a patch's luminance spread;
// - `takesSettingsNote`: the 6610i's three notes, the 6220's one, the 5140's one, any other product unknown;
// - `settingsIn`, `settingsTaken`: the settings messages the network sent and the phone has whole, by its whole log;
// - `toHome`: a press not taken is repeated; a covered way back pressed once it is what is at its centre; one never
//   taken fails, saying the page;
// - `restoredIn`: a restore found past a busy trace's lines, never one from before the load;
// - `pressTaken`: a moving or covered target pressed where it stands still and is at its centre; a press that did not
//   land repeated; one taken late never repeated; one never taken a failure saying the page; a `refusal` failing at
//   once in the page's words; a `once` press made once;
// - `askImage`, `clickImage`: a registry image's download in the row before the new-phone dialog, pressed once; a
//   refused one leaves no dialog and its button's words as they were;
// - `clickSettled`: a press made once the target is still and at its centre, never on a toast over it;
// - `makePhone`: made once the image is listed by the module that runs it, never before; its card in its slot listed a
//   moment later waited for; none in it, or no slot listed, a failure saying so; a model without a slot asked nothing.
import assert from "node:assert/strict";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

import {
  afterPress,
  askImage,
  clickImage,
  clickSettled,
  driveNotes,
  changedShape,
  clockSaid,
  keptRunning,
  lostTo,
  makePhone,
  middleShape,
  otherShape,
  pressTaken,
  ranFromStart,
  restoredIn,
  sameShape,
  SETTINGS_NOTE,
  settingsIn,
  settingsTaken,
  SHAPE_FLOOR,
  soundStart,
  spreadAt,
  STILL_CLOCK_RESTARTS,
  takesSettingsNote,
  toHome,
  untilDrawn,
} from "./drive.mjs";

/** A page whose reads answer `reads` in turn (the last again once they run out), each `{ frames, at }`, after `ms`. */
function page(reads, ms = 0) {
  let i = 0;
  const asked = [];
  return {
    asked,
    eval: async (expr) => {
      asked.push(expr);
      await new Promise((ok) => setTimeout(ok, ms));
      return reads[Math.min(i++, reads.length - 1)];
    },
  };
}

test("done as soon as the page, its frames drawn, says so: the reading answered", async () => {
  const p = page([
    { frames: 2, at: { done: false, menus: [{ state: "closed" }] } },
    { frames: 2, at: { done: true, menus: [] } },
  ]);
  const at = await untilDrawn(p, "({ done: true })", "no menu open");
  assert.deepEqual(at, { done: true, menus: [] });
  assert.equal(p.asked.length, 2);
  // the page's expression read after two of its frames, a frame's wait bounded
  assert.match(p.asked[0], /requestAnimationFrame\(\(\) => requestAnimationFrame/);
  assert.match(p.asked[0], /at: \(\(\{ done: true \}\)\)/);
});

test("a page that draws slowly is waited for past the wall's seconds, until it has drawn the frames", async () => {
  // a frame per read: past the 20 ms wall long before 8 frames, done on the 6th read
  const reads = [...Array(5).fill({ frames: 1, at: { done: false } }), { frames: 1, at: { done: true } }];
  const p = page(reads, 15);
  const at = await untilDrawn(p, "x", "slow", { frames: 8, wall: 20, backstop: 10_000 });
  assert.deepEqual(at, { done: true });
  assert.equal(p.asked.length, 6);
});

test("a page that draws its frames and is still not done fails, saying the frames, the seconds and its last reading", async () => {
  const p = page([
    { frames: 2, at: { done: false, menus: [{ name: "View", state: "closed", motion: ["exit finished"] }] } },
  ]);
  await assert.rejects(untilDrawn(p, "x", "no menu open", { frames: 6, wall: 0, backstop: 10_000 }), (e) => {
    assert.match(e.message, /^timed out waiting for no menu open: 6 frames drawn in \d+\.\d s; /);
    assert.match(e.message, /"menus":\[\{"name":"View","state":"closed","motion":\["exit finished"\]\}\]/);
    assert.doesNotMatch(e.message, /"done"/);
    return true;
  });
  assert.equal(p.asked.length, 3);
});

test("a page that draws nothing fails at the wall's backstop", async () => {
  const p = page([{ frames: 0, at: { done: false } }], 10);
  const t = Date.now();
  await assert.rejects(untilDrawn(p, "x", "hung", { frames: 6, wall: 0, backstop: 150 }), {
    message: /^timed out waiting for hung: 0 frames drawn in \d+\.\d s; \{\}$/,
  });
  assert.ok(Date.now() - t >= 150);
});

test("a page whose tab is not in front: its frames never counted, its failure says it was hidden", async () => {
  // its reads say frames (a hidden page's own timer, or a frame let through), none of them counted
  const p = page([{ frames: 2, shown: "hidden", at: { done: false, menus: [] } }], 10);
  const t = Date.now();
  await assert.rejects(untilDrawn(p, "x", "no menu open", { frames: 4, wall: 0, backstop: 150 }), (e) => {
    assert.match(
      e.message,
      /^timed out waiting for no menu open: 0 frames drawn in \d+\.\d s, the page hidden at \d+ of \d+ reads \(its tab not in front: it draws no frames\); \{"menus":\[\]\}$/,
    );
    return true;
  });
  assert.ok(Date.now() - t >= 150, "waited for the backstop, never taken for a page that drew its frames");
});

test("a card's menu after its item's press: done once the item took it; closed by a blur, opened once more; again, or closed without a blur, a failure", () => {
  const seen = (chosen, blurs) => ({ chosen, blurs });
  // the item took the press: done, whatever else happened (a blur after it closed nothing of it)
  assert.equal(afterPress(seen(true, []), 0), "done");
  assert.equal(afterPress(seen(true, [48]), 0), "done");
  assert.equal(afterPress(seen(true, [48]), 1), "done");
  // closed without its item while the window lost focus (the item gone before the press, or the press landing on
  // nothing): opened and pressed once more
  assert.equal(afterPress(seen(false, [48]), 0), "reopen");
  // ... and a second time: a failure that names what took the focus
  assert.equal(afterPress(seen(false, [52]), 1), "blurred");
  // closed without its item and without a blur: nothing to try again
  assert.equal(afterPress(seen(false, []), 0), "closed");
  assert.equal(afterPress(seen(false, []), 1), "closed");
});

test("what took the focus: the desktop host's last record, or another window where there is none", () => {
  const host = {
    focus: [
      { ms: 1, program: "explorer.exe", title: "" },
      { ms: 2, program: "ngfxe-desktop.exe", title: "focus thief" },
    ],
  };
  assert.equal(lostTo(host), "ngfxe-desktop.exe (focus thief)");
  assert.equal(lostTo({ focus: [] }), "another window");
  assert.equal(lostTo(null), "another window");
  assert.equal(lostTo(undefined), "another window");
});

test("the first context's clock in words: frozen only after a second running, not started yet, moving, stopped as it stood", () => {
  // a context's clock over its readings: `moved` its last change (null: never), `running` the longest it read running
  // since, `states` the states since, `state` its last
  const clock = (context, readings, first, last, ms, moved, running, states, state = states.at(-1)) => ({
    context,
    readings,
    first,
    last,
    ms,
    moved_ms: moved,
    still_running_ms: running,
    still_states: states,
    state,
  });
  // the host's audio clock stuck: the first context reads the same, running, at every reading
  assert.equal(
    clockSaid([clock(0, 172, 0.010667, 0.010667, [180, 17280], null, 17100, ["running"])]),
    "the first context's clock frozen from the start: 0.011 s at +0.2 s, still 0.011 s at +17.3 s, 17100 ms of it running (172 readings)",
  );
  // ... and so does each that replaced it, but the one just made, its device not started
  assert.equal(
    clockSaid([
      clock(0, 40, 0.010667, 0.010667, [100, 4000], null, 3900, ["running"]),
      clock(1, 40, 0, 0, [4100, 8000], null, 3900, ["running"]),
      clock(2, 4, 0, 0, [8100, 8400], null, 300, ["running"]),
    ]),
    "the first context's clock frozen from the start: 0.011 s at +0.1 s, still 0.011 s at +4.0 s, 3900 ms of it running (40 readings); 2 more contexts, 1 of them frozen from the start",
  );
  // just started: the same for less than a second of running — its device slow to start, not stuck
  assert.equal(
    clockSaid([clock(0, 6, 0, 0, [100, 600], null, 500, ["running"])]),
    "the first context's clock not started yet: 0.000 s over 500 ms (running)",
  );
  // suspended throughout (before the person's gesture, the sound held): standing still by right
  assert.equal(
    clockSaid([clock(0, 50, 0, 0, [0, 4900], null, 0, ["suspended"])]),
    "the first context's clock not started yet: 0.000 s over 4900 ms (suspended)",
  );
  // a clock that runs: it changed until its last reading
  assert.equal(
    clockSaid([clock(0, 246, 12.4, 37, [50, 24700], 24700, 0, ["running"])]),
    "the first context's clock moving: 12.400 s at +0.1 s, 37.000 s at +24.7 s",
  );
  // one that ran, then stood still for a second and more while running
  assert.equal(
    clockSaid([clock(0, 100, 1, 4.5, [0, 9900], 3500, 6400, ["running"])]),
    "the first context's clock moving, then stopped while running: 1.000 s at +0.0 s, 4.500 s from +3.5 s to +9.9 s",
  );
  // one that ran, then was suspended (the page hidden): stopped, by its state
  assert.equal(
    clockSaid([clock(0, 100, 1, 4.5, [0, 9900], 3500, 0, ["suspended"])]),
    "the first context's clock moving, then stopped (suspended): 1.000 s at +0.0 s, 4.500 s from +3.5 s to +9.9 s",
  );
  assert.equal(
    clockSaid([clock(0, 1, 0.5, 0.5, [300, 300], null, 0, ["running"])]),
    "the first context's clock read once: 0.500 s at +0.3 s (running)",
  );
  assert.equal(clockSaid([]), "no context's clock heard");
});

/** The sound tap's windows, one each 100 ms from 4000: `runs` in turn, each `[state, context, clocks]`, a window per
 *  clock. */
function tapped(...runs) {
  let ms = 3900;
  return runs.flatMap(([state, context, clocks]) =>
    clocks.map((clock) => [(ms += 100), state, 0, 0, context, "sink", clock]),
  );
}

test("the page's sound ran from its start, a clock that stood still restarted no more than allowed", () => {
  const ran = (w) => ranFromStart(soundStart(w), 3000);
  // running at once, its clock moving
  const plain = tapped(["running", 0, [0, 0.1, 0.2, 0.3]]);
  assert.deepEqual(soundStart(plain), {
    first: 4000,
    ran: 4000,
    starting_ms: 0,
    before: [],
    after: [[0, "running", 0, 0]],
    restarts: [],
  });
  assert.equal(ran(plain), true);
  // suspended a little first, as the browser starts its device; too long is the autoplay rule's
  const late = soundStart(tapped(["suspended", 0, [0, 0]], ["running", 0, [0, 0.1]]));
  assert.deepEqual([late.starting_ms, late.before], [200, ["suspended"]]);
  assert.equal(ranFromStart(late, 3000), true);
  assert.equal(ranFromStart(late, 100), false);
  // an audio device 1.7 s late, the clock at 0 until then and left alone
  const slow = soundStart(tapped(["running", 0, [...Array(17).fill(0), 0.05, 0.1, 0.2]]));
  assert.deepEqual([slow.starting_ms, slow.restarts], [0, []]);
  assert.equal(ranFromStart(slow, 3000), true);
  // the clock stood still, the page suspended and resumed the context, and it moves
  const mended = tapped(["running", 0, [0, 0, 0]], ["suspended", 0, [0, 0]], ["running", 0, [0, 0, 0.1, 0.2]]);
  assert.deepEqual(soundStart(mended).restarts, [{ ms: 300, to: "suspended", moved: false }]);
  assert.equal(ran(mended), STILL_CLOCK_RESTARTS >= 1);
  // ... or replaced it at a tap: the old one's windows go on, closed, between the new one's
  const replaced = [
    ...tapped(["running", 0, [0, 0, 0]]),
    [4300, "running", 0, 0, 1, "sink", 0],
    [4310, "running", 0, 0, 0, "sink", 0],
    [4400, "running", 0, 0, 1, "sink", 0.1],
    [4410, "closed", 0, 0, 0, "sink", 0],
    [4500, "running", 0, 0, 1, "sink", 0.2],
    [4510, "closed", 0, 0, 0, "sink", 0],
  ];
  assert.deepEqual(soundStart(replaced).restarts, [{ ms: 300, to: "replaced", moved: false }]);
  assert.equal(ran(replaced), STILL_CLOCK_RESTARTS >= 1);
});

test("the page's sound stopped after its start: once its clock had moved, too often, for good, or never ran", () => {
  const ran = (w) => ranFromStart(soundStart(w), 3000);
  // it was heard, then suspended
  const cut = tapped(["running", 0, [0, 0.1, 0.2]], ["suspended", 0, [0.2]], ["running", 0, [0.2, 0.3]]);
  assert.deepEqual(soundStart(cut).restarts, [{ ms: 300, to: "suspended", moved: true }]);
  assert.equal(ran(cut), false);
  assert.equal(keptRunning(soundStart(cut)), false);
  // one restart more than allowed, though the clock stood still before each
  const again = [
    ["running", 0, [0, 0]],
    ["suspended", 0, [0]],
  ];
  const often = tapped(
    ...Array(STILL_CLOCK_RESTARTS + 1)
      .fill(again)
      .flat(),
    ["running", 0, [0, 0.1]],
  );
  assert.equal(soundStart(often).restarts.length, STILL_CLOCK_RESTARTS + 1);
  assert.equal(ran(often), false);
  assert.equal(keptRunning(soundStart(often)), false);
  // restarted, and suspended at the end
  assert.equal(ran(tapped(["running", 0, [0, 0]], ["suspended", 0, [0, 0]])), false);
  // the autoplay rule's: suspended throughout
  const held = soundStart(tapped(["suspended", 0, [0, 0, 0]]));
  assert.deepEqual([held.first, held.ran, held.starting_ms, held.before], [4000, null, null, ["suspended"]]);
  assert.equal(ranFromStart(held, 3000), false);
  // no sound at all: a kept sound's windows are not the phone's output
  assert.equal(ran([]), false);
  assert.equal(ran([[4000, "running", 0.1, 0.2, 0, "kept", 1]]), false);
});

/** A fake screen in `pngPixels`' shape: 128 pixels square, white, each of `marks` (`[x, y, w, h, rgb]`) painted over
 *  it, then every channel scaled by `light` (the page's dimming: 0.4 with the display's light out). */
function picture(marks, light = 1, ground = [255, 255, 255]) {
  const [w, h] = [128, 128];
  const px = Buffer.alloc(w * h * 4);
  const paint = (x0, y0, mw, mh, rgb) => {
    for (let y = y0; y < y0 + mh; y++) {
      for (let x = x0; x < x0 + mw; x++) {
        px.set([...rgb.map((c) => Math.round(c * light)), 255], (y * w + x) * 4);
      }
    }
  };
  paint(0, 0, w, h, ground);
  for (const [x, y, mw, mh, rgb] of marks) paint(x, y, mw, mh, rgb);
  return { w, h, px };
}

const INK = [17, 17, 102];
// the idle screen: the operator's name across its middle, the softkeys' words, the signal's bars and the battery's
const NAME = [...Array(13)].map((_, i) => [14 + i * 8, 44, 5, 9, [0, 0, 0]]);
const KEYS = [
  [2, 112, 26, 10, [0, 0, 0]],
  [84, 112, 42, 10, [0, 0, 0]],
];
const BARS = (n) => [...Array(n)].map((_, i) => [1, 14 + i * 7, 7, 5, INK]);
const BATTERY = [...Array(5)].map((_, i) => [120, 14 + i * 7, 7, 5, INK]);
const IDLE = [...NAME, ...KEYS, ...BARS(5), ...BATTERY];

test("a screen's shape: the idle screen greyed, lit again or with its bars moved the same; a note over it another", () => {
  const idle = picture(IDLE);
  // greyed: the display's light out (the page's 40%), and on the way up
  assert.equal(otherShape(picture(IDLE, 0.4), idle), false);
  assert.equal(otherShape(picture(IDLE, 0.55), idle), false);
  assert.deepEqual(middleShape(picture(IDLE, 0.4)), middleShape(idle));
  // the signal's bars moved, lit or greyed: outside the middle
  const dipped = [...NAME, ...KEYS, ...BARS(3), ...BATTERY];
  assert.equal(otherShape(picture(dipped), idle), false);
  assert.equal(otherShape(picture(dipped, 0.4), idle), false);
  // a note the note's size over it (a framed box, its words, the softkeys' words changed)
  const box = [
    [10, 30, 108, 70, [0, 0, 0]],
    [12, 32, 104, 66, [170, 190, 230]],
    ...[...Array(3)].map((_, r) => [...Array(9)].map((_, i) => [16 + i * 10, 38 + r * 18, 6, 10, [0, 0, 0]])).flat(),
  ];
  const note = picture([...IDLE, ...box]);
  assert.equal(otherShape(note, idle), true);
  assert.equal(otherShape(picture([...IDLE, ...box], 0.4), idle), true);
  // a small icon on the idle screen (an accessory's): the same shape
  assert.equal(otherShape(picture([...IDLE, [60, 76, 7, 5, [0, 0, 0]]]), idle), false);
});

test("a luminance spread: none where no point is in the picture, 0 on a flat patch, half black and half white 127.5", () => {
  const black = [0, 0, 0];
  const pic = picture([[0, 0, 8, 4, black]]);
  const at = ([x, y]) => [x, y];
  const patch = (x0, y0) => [...Array(16)].map((_, i) => [x0 + (i % 8), y0 + Math.floor(i / 8)]);
  assert.equal(spreadAt(pic, [], at), null);
  assert.equal(spreadAt(pic, [[0, 200]], at), null, "past the picture's end");
  assert.equal(spreadAt(pic, patch(0, 0), at), 0, "all black");
  assert.equal(spreadAt(pic, patch(40, 40), at), 0, "all white");
  // two rows of black over two of white
  assert.equal(spreadAt(pic, patch(0, 3), at), 127.5);
  // the mapping places each point: the white patch read at the black one's place
  assert.equal(
    spreadAt(pic, patch(40, 40), ([x, y]) => [x - 40, y - 40]),
    0,
  );
  assert.equal(
    spreadAt(pic, patch(40, 43), ([x, y]) => [x - 40, y - 40]),
    127.5,
  );
});

test("a flat screen has no shape and is never another: a blank, a uniform grey, a spread under the floor", () => {
  const idle = picture(IDLE);
  for (const flat of [
    picture([], 1, [255, 255, 255]),
    picture([], 1, [0, 0, 0]),
    picture([], 0.4),
    // a frame caught mid-draw: a faint trace, under the floor
    picture([[20, 40, 80, 20, [255 - SHAPE_FLOOR + 1, 255 - SHAPE_FLOOR + 1, 255 - SHAPE_FLOOR + 1]]]),
  ]) {
    assert.equal(middleShape(flat), null);
    assert.equal(otherShape(flat, idle), false);
    assert.equal(otherShape(idle, flat), false);
  }
  // at the floor, a shape
  const faint = [20, 40, 80, 20, [255 - SHAPE_FLOOR, 255 - SHAPE_FLOOR, 255 - SHAPE_FLOOR]];
  assert.notEqual(middleShape(picture([faint])), null);
  assert.equal(otherShape(picture([faint]), idle), true);
});

test("the operator's settings notes a phone shows: the 6610i's three, the 6220's, the 5140's, the 3220's and the 6230's one, another not known, in words", () => {
  assert.deepEqual(takesSettingsNote("RM-37"), [
    ["lsk", "down", "lsk"],
    ["lsk", "down", "lsk"],
    ["lsk", "down", "lsk"],
  ]);
  assert.deepEqual(takesSettingsNote("RH-20"), [["lsk", "down", "lsk"]]);
  assert.deepEqual(takesSettingsNote("NPL-5"), [["lsk", "down", "select"]]);
  assert.deepEqual(takesSettingsNote("RH-37"), [["select", "select"]]);
  assert.deepEqual(takesSettingsNote("RH-12"), [["lsk", "select", "select"]]);
  // the phones the scenes that answer the note start (pop-port, headset, the radio's journey, Try it, the sound's
  // return, the 5140's world, the 3220's stage layers)
  assert.deepEqual(Object.keys(SETTINGS_NOTE).sort(), ["NPL-5", "RH-12", "RH-20", "RH-37", "RM-37"]);
  for (const other of ["AB-12", "", undefined, "toString"]) {
    assert.throws(() => takesSettingsNote(other), {
      message: `${other}: whether it takes the operator's settings note is not known (takesSettingsNote)`,
    });
  }
});

test("the operator's settings on the phone: as many as the network sent, each one's last short message taken", async () => {
  const sent = (octets) => `NET  settings for the phone from 1515 (browser): ${octets} octets in 2 message(s)`;
  const part = (n) => `NET  settings delivered to the phone (message ${n} of 2)`;
  const log = [sent(150), sent(160), sent(140)];
  assert.deepEqual(settingsIn(""), { sent: 0, taken: 0 });
  assert.deepEqual(settingsIn(log.join("\n")), { sent: 3, taken: 0 });
  // a service message and a part the phone refused are neither
  log.push(part(1), part(2), "NET  service message delivered to the phone (message 1 of 1)");
  log.push("NET  settings refused by the phone (message 1 of 2, RP cause 22); the service centre tries again in 5 s");
  log.push(part(1), part(2), part(1));
  // a Windows log's line ends
  assert.deepEqual(settingsIn(log.join("\r\n")), { sent: 3, taken: 2 });
  // read as it grows, more of other lines in it than the page's own log keeps: the count comes once the last is whole
  const busy = Array.from({ length: 200 }, (_, i) => traceLine(i));
  const logs = ["", log.slice(0, 3), null, [...log, ...busy], [...log, ...busy, part(2), ...busy]];
  let i = 0;
  const p = {
    eval: async (expr) => {
      if (!expr.includes("session.log")) return { phone: { open: true, key: "phone:a", guest_ms: i * 1000 } };
      const now = logs[Math.min(i++, logs.length - 1)];
      if (now === null) throw new Error("the file is being written");
      return typeof now === "string" ? now : now.join("\n");
    },
  };
  assert.equal(await settingsTaken(p), 3);
  assert.equal(i, logs.length);
});

test("one screen whatever its light: a dark reference is the lit idle screen, an icon on it another, a flat one neither", () => {
  const lit = picture(IDLE);
  // the idle screen taken with the display's light out (the page's 40%), then found lit (100%), or coming up (83%)
  for (const dark of [picture(IDLE, 0.4), picture(IDLE, 0.83)]) {
    assert.equal(sameShape(dark, lit), true);
    assert.equal(sameShape(lit, dark), true);
    assert.equal(changedShape(dark, lit), false);
  }
  // the signal's bars moved meanwhile: outside the middle, the same screen
  assert.equal(sameShape(picture([...NAME, ...KEYS, ...BARS(2), ...BATTERY], 0.4), lit), true);
  // an accessory's icon come on it, lit or dark: another screen, its shape changed
  const icon = [60, 76, 7, 5, [0, 0, 0]];
  for (const light of [1, 0.4]) {
    assert.equal(sameShape(picture([...IDLE, icon], light), lit), false);
    assert.equal(changedShape(picture([...IDLE, icon], light), lit), true);
  }
  // a screen without a shape: neither the same nor changed, so a wait for either keeps waiting
  for (const flat of [picture([], 1), picture([], 0.4)]) {
    assert.equal(sameShape(flat, lit), false);
    assert.equal(changedShape(flat, lit), false);
    assert.equal(sameShape(flat, flat), false);
  }
});

/** A fake model page whose header Home button (at 20,20) takes the presses `takes` names (by press number, from 0) and
 *  is covered for its first `covered` reads of its centre (a toast over it: a press then lands on the toast). Its reads
 *  answer as the page's do: its state, the button's centre and what is there, the new-phone dialog gone, the page's
 *  facts. */
function homeBack({ takes, covered = 0 }) {
  const page = { route: "model", flow: { configuring: false, product: "AB-12" } };
  let hits = 0;
  const presses = [];
  const over = () => hits <= covered;
  return {
    presses,
    page,
    send: async () => {},
    click: async (x, y) => {
      const n = presses.length;
      const onToast = over();
      presses.push({ x, y, onToast });
      if (!onToast && takes(n)) page.route = "home";
    },
    eval: async (expr) => {
      if (expr === "window.__ngfxe ? window.__ngfxe.state() : null") return { ...page };
      if (expr.includes("[data-new-phone]") && expr.includes("pointerEvents")) return true;
      if (expr.includes("Home's facts"))
        return {
          route: page.route,
          flow: page.flow,
          dialogs: [],
          menus: [],
          toasts: over() ? ["1 firmware image(s) and 0 phone(s) taken in"] : [],
          pointer: "auto",
          home: [0, 0, 40, 40],
          at: over() ? 'li[data-sonner-toast] "1 firmware image(s) and 0 phone(s) taken in"' : 'button "All phones"',
          at_home: !over(),
        };
      if (expr.includes("elementFromPoint")) {
        hits++;
        return !over();
      }
      if (expr.includes("scrollIntoView")) return { x: 20, y: 20, w: 40, h: 40 };
      throw new Error(`a read the test's page does not answer: ${expr.slice(0, 80)}`);
    },
  };
}

test("the way back pressed and not taken is pressed again: Home reached", async () => {
  const p = homeBack({ takes: (n) => n > 0 });
  const s = await toHome(p, { tryMs: 600 });
  assert.equal(s.route, "home");
  assert.equal(p.presses.length, 2);
});

test("the way back covered for a moment is pressed once it is what is at its centre: one press, taken", async () => {
  const p = homeBack({ takes: () => true, covered: 3 });
  const s = await toHome(p, { tryMs: 3000 });
  assert.equal(s.route, "home");
  assert.deepEqual(
    p.presses.map((x) => x.onToast),
    [false],
  );
});

/** A try whose every press must be made: a target stands still once two looks 250 ms apart agree, and a loaded
 *  computer's timer may come much later than that. */
const LATE_TIMER_MS = 2000;

test("a way back never taken fails saying the page: its route and flow, what overlays it, what is at the press", async () => {
  const p = homeBack({ takes: () => false });
  await assert.rejects(toHome(p, { tryMs: LATE_TIMER_MS }), (e) => {
    assert.match(e.message, /^Home never reached: 3 presses of the way back, none taken/);
    assert.match(e.message, /"route":"model"/);
    assert.match(e.message, /"flow":\{"configuring":false,"product":"AB-12"\}/);
    assert.match(e.message, /"at":"button \\"All phones\\""/);
    return true;
  });
  assert.equal(p.presses.length, 3);
});

/** A trace line of the phone's session, as a busy phase prints some 200 a second of the machine's time. */
const traceLine = (i) =>
  `trace  step ${String(600_000_000 + i * 4000)}  port 0xEE  ${String(i % 256).padStart(2, "0")}`;

test("a snapshot's restore read in the phone's whole log: past a busy trace's lines, never one from before the load", () => {
  const before = [
    ...Array.from({ length: 30 }, (_, i) => traceLine(i)),
    "restored  snapshots/earlier.snap at step 512000000 (the window)",
    ...Array.from({ length: 20 }, (_, i) => traceLine(30 + i)),
  ];
  // the load asked here: the log's length then, the restore and then a busy phase's lines before the first look
  const from = before.length;
  const line = "restored  snapshots/2026-11-19T08-20-43.snap at step 616000000 (the window)";
  const after = [traceLine(50), line, ...Array.from({ length: 150 }, (_, i) => traceLine(51 + i))];
  const log = [...before, ...after, ""].join("\n");
  assert.equal(restoredIn(log, from), line);
  // the page's own log, its last 40 lines: the restore long gone from it (the scene's check read that)
  assert.equal(
    [...before, ...after].slice(-40).some((l) => /snapshot/i.test(l) && /load|restor/i.test(l)),
    false,
  );
  // before the load, the earlier restore is no answer; nothing after the log's end
  assert.equal(restoredIn([...before, ""].join("\n"), from), null);
  assert.equal(restoredIn(log, before.length + after.length), null);
  // a Windows log's line ends
  assert.equal(restoredIn(log.replace(/\n/g, "\r\n"), from), line);
});

/** A fake page whose one button (`[data-test] button`, "Go") is at (100, 200) once still, elsewhere for its first
 *  `moves` reads (a layout being fitted) and covered for its first `covered` reads of its centre (a press then lands on
 *  the cover). A press there lands when `lands(n)` says (by press number, from 0): the button busy at once (`shows`)
 *  and `taken` coming `takenAfter` ms later; with `refusedAfter`, the page shows its refusal that many ms after the
 *  first press, landed or not. Its reads answer as the page's do: state, the button's centre and what is there, the
 *  press's signs and facts. */
function pressPage({
  moves = 0,
  covered = 0,
  lands = () => true,
  shows = true,
  takenAfter = 0,
  refusedAfter = null,
} = {}) {
  const at = { x: 100, y: 200 };
  let reads = 0;
  let hits = 0;
  let busy = false;
  let takenAt = null;
  let refusedAt = null;
  const presses = [];
  const point = () => {
    const i = reads++;
    return i < moves ? { x: at.x + (moves - i) * 7, y: at.y + (moves - i) * 3 } : { ...at };
  };
  // covered until `covered` reads of what is at its centre have been made
  const over = () => hits < covered;
  return {
    presses,
    send: async () => {},
    click: async (x, y) => {
      const n = presses.length;
      const onTarget = Math.abs(x - at.x) <= 0.5 && Math.abs(y - at.y) <= 0.5 && !over();
      presses.push({ x, y, onTarget });
      if (onTarget && lands(n) && takenAt === null) {
        busy = shows;
        takenAt = Date.now() + takenAfter;
      }
      if (onTarget && refusedAfter !== null && refusedAt === null) refusedAt = Date.now() + refusedAfter;
    },
    eval: async (expr) => {
      if (expr === "window.__ngfxe ? window.__ngfxe.state() : null") {
        const refused = refusedAt !== null && Date.now() >= refusedAt;
        const message = refused ? { text: "Go cannot start: the test's reason", error: true } : null;
        return { route: "home", flow: {}, dialog: null, message, notice: null };
      }
      if (expr === "/* taken */ true") return takenAt !== null && Date.now() >= takenAt;
      if (expr.includes("a press's signs"))
        return JSON.stringify({ route: "home", dialog: null, target: ["Go", busy ? "true" : null] });
      if (expr.includes("a press's facts"))
        return {
          route: "home",
          toasts: over() ? ["a toast"] : [],
          at: over() ? "li[data-sonner-toast]" : 'button "Go"',
        };
      if (expr.includes("a press's point")) {
        const hit = !over();
        hits++;
        return { ...point(), hit };
      }
      // `centre`'s read, a press at a centre read once (the drivers' `click`): where the button is now
      if (expr.includes("scrollIntoView")) return { ...point(), w: 40, h: 20 };
      if (expr.includes("elementFromPoint")) {
        const hit = !over();
        hits++;
        return hit;
      }
      throw new Error(`a read the test's page does not answer: ${expr.slice(0, 80)}`);
    },
  };
}

const GO = { taken: "/* taken */ true", what: "the test's Go", tryMs: 600, lateMs: 3000 };

test("a press on a target that moves as the page settles goes where it stands still: one press, taken", async () => {
  const p = pressPage({ moves: 3 });
  assert.equal(await pressTaken(p, "[data-test] button", "Go", GO), true);
  assert.deepEqual(
    p.presses.map((x) => x.onTarget),
    [true],
  );
});

test("a press on a target covered for a moment is made once it is what is at its centre: one press, taken", async () => {
  const p = pressPage({ covered: 3 });
  assert.equal(await pressTaken(p, "[data-test] button", "Go", GO), true);
  assert.deepEqual(
    p.presses.map((x) => x.onTarget),
    [true],
  );
});

test("a press that did not land, the page showing no sign of it, is made again: taken at the second", async () => {
  const p = pressPage({ lands: (n) => n > 0 });
  assert.equal(await pressTaken(p, "[data-test] button", "Go", GO), true);
  assert.equal(p.presses.length, 2);
});

test("a press taken late, after its wait, is never made again: the page showed it landed; one press, said", async () => {
  driveNotes.splice(0);
  const p = pressPage({ takenAfter: 1500 });
  assert.equal(await pressTaken(p, "[data-test] button", "Go", GO), true);
  assert.equal(p.presses.length, 1, `pressed ${String(p.presses.length)} times`);
  assert.match(driveNotes.join("\n"), /the test's Go: taken late, \d+ ms after its press \(pressed once\)/);
  driveNotes.splice(0);
});

test("a press never taken fails, saying the page at each of its three presses", async () => {
  const p = pressPage({ lands: () => false });
  await assert.rejects(pressTaken(p, "[data-test] button", "Go", { ...GO, tryMs: LATE_TIMER_MS }), (e) => {
    assert.match(e.message, /^the test's Go never taken: 3 presses, none landed: /);
    assert.match(e.message, /"route":"home"/);
    return true;
  });
  assert.equal(p.presses.length, 3);
});

test("a press the page refuses at once, saying why, fails in the page's words: pressed once, never again", async () => {
  const p = pressPage({ lands: () => false, refusedAfter: 0 });
  await assert.rejects(pressTaken(p, "[data-test] button", "Go", { ...GO, refusal: true }), (e) => {
    assert.match(
      e.message,
      /^the test's Go: refused, in the page's words "Go cannot start: the test's reason" \(pressed once, never again\)$/,
    );
    return true;
  });
  assert.equal(p.presses.length, 1, `pressed ${String(p.presses.length)} times`);
});

test("a press that landed and is refused during its late wait fails as the page says so, not at the wait's end", async () => {
  const p = pressPage({ takenAfter: Infinity, refusedAfter: 1000 });
  const t0 = Date.now();
  await assert.rejects(
    pressTaken(p, "[data-test] button", "Go", { ...GO, refusal: true }),
    /^Error: the test's Go: refused, in the page's words "Go cannot start: the test's reason" \(pressed once, never again\)$/,
  );
  const ms = Date.now() - t0;
  assert.ok(ms < GO.tryMs + 1500, `failed ${String(ms)} ms after its press (its late wait ${String(GO.lateMs)} ms)`);
  assert.equal(p.presses.length, 1);
});

test("a press never made twice (`once`), its page showing nothing until what it brings, is taken when that comes: one press", async () => {
  driveNotes.splice(0);
  const p = pressPage({ shows: false, takenAfter: 1500 });
  assert.equal(await pressTaken(p, "[data-test] button", "Go", { ...GO, once: true }), true);
  assert.equal(p.presses.length, 1, `pressed ${String(p.presses.length)} times`);
  assert.match(driveNotes.join("\n"), /the test's Go: taken late, \d+ ms after its press \(pressed once\)/);
  driveNotes.splice(0);
});

test("a press never made twice (`once`) that brings nothing fails after its late wait, saying the page: one press", async () => {
  const p = pressPage({ lands: () => false });
  await assert.rejects(pressTaken(p, "[data-test] button", "Go", { ...GO, once: true, lateMs: 600 }), (e) => {
    assert.match(
      e.message,
      /^the test's Go: pressed once \(never twice: `once`\), the page showing no sign of it, and not taken in 1\.2 s: /,
    );
    assert.match(e.message, /"route":"home"/);
    return true;
  });
  assert.equal(p.presses.length, 1, `pressed ${String(p.presses.length)} times`);
});

/** The image of the registry not here that `imagePage`'s row is for. */
const IMAGE = "zz-registry-r3-m25";

/** A fake model page with one row, a registry image not here (`IMAGE`), its one button
 *  (`li[data-image] button[data-start-new]`) at (300, 400): a press starts the download in the row at once (the button
 *  showing its percentage, never busy), which ends done `downloadMs` later and opens the new-phone dialog, or with
 *  `refuse` ends refused 300 ms in, no dialog, the button's words restored. A press during the download does nothing;
 *  one after a refusal starts another. Its reads answer as the page's do, and any other expression runs over the fake's
 *  own document and window. */
function imagePage({ downloadMs = 0, refuse = false } = {}) {
  const at = { x: 300, y: 400 };
  const presses = [];
  let began = null;
  const transfer = () => {
    if (began === null) return null;
    const ms = Date.now() - began;
    if (refuse) return ms < 300 ? { kind: "running", done: 4096, resumed: 0 } : { kind: "failed", error: "changed" };
    return ms < downloadMs ? { kind: "running", done: 4096 + ms, resumed: 0 } : { kind: "done", key: "zz-registry" };
  };
  const dialog = () => transfer()?.kind === "done";
  const words = () => (transfer()?.kind === "running" ? "37 %" : "Download and start");
  const state = () => {
    const t = transfer();
    const transfers = t ? { [IMAGE]: t } : {};
    return { route: "model", flow: {}, dialog: null, message: null, notice: null, images: { transfers } };
  };
  const button = { textContent: "", getAttribute: () => null };
  const rowButtons = [`[data-image="${IMAGE}"] button[data-start-new]`, "li[data-image] button[data-start-new]"];
  const document = {
    querySelector: (sel) => {
      if (sel === "[data-new-phone]") return dialog() ? {} : null;
      return rowButtons.includes(sel) ? button : null;
    },
    querySelectorAll: () => [],
  };
  return {
    presses,
    transfer,
    send: async () => {},
    click: async (x, y) => {
      presses.push({ x, y, words: words() });
      const k = transfer()?.kind;
      if (k === "running" || k === "done") return;
      began = Date.now();
    },
    eval: async (expr) => {
      if (expr === "window.__ngfxe ? window.__ngfxe.state() : null") return state();
      if (expr.includes("a press's point")) return { ...at, hit: true };
      if (expr.includes("a press's signs")) {
        return JSON.stringify({ route: "model", dialog: null, dialogs: dialog() ? 1 : 0, target: [words(), null] });
      }
      if (expr.includes("a press's facts")) return { route: "model", at: `button[data-start-new] "${words()}"` };
      // `settledCentre`'s reads (`pressTaken`'s point): the button's centre, and what is at it -- the button
      if (expr.includes("scrollIntoView")) return { ...at, w: 160, h: 36 };
      if (expr.includes("elementFromPoint")) return true;
      return runInNewContext(expr, { document, window: { __ngfxe: { state } }, JSON });
    },
  };
}

test("an image's Start whose download comes before its dialog is taken as the download begins: pressed once, under way", async () => {
  for (const [how, press] of [
    ["askImage", (p) => askImage(p, IMAGE)],
    ["clickImage's Start", (p) => clickImage(p, IMAGE, "Start")],
  ]) {
    const p = imagePage({ downloadMs: 12_000 });
    await press(p);
    assert.equal(p.transfer()?.kind, "running", `${how}: answered with the download under way`);
    assert.deepEqual(
      p.presses.map((x) => x.words),
      ["Download and start"],
      `${how}: pressed once`,
    );
  }
});

test("a refused image's Start is pressed once: no dialog and its button's words back as before, its refusal what it brought", async () => {
  const p = imagePage({ refuse: true });
  await askImage(p, IMAGE);
  await new Promise((ok) => setTimeout(ok, 400));
  assert.equal(p.transfer()?.kind, "failed");
  assert.equal(p.presses.length, 1, `pressed ${String(p.presses.length)} times (another press, another download)`);
});

test("a settled press waits until its target is what is at its centre: a toast over it has its moment, one press", async () => {
  const p = pressPage({ covered: 3 });
  await clickSettled(p, "[data-test] button", "Go");
  assert.deepEqual(
    p.presses.map((x) => x.onTarget),
    [true],
  );
});

test("a settled press whose target stays covered fails, saying what is at its centre, and presses nothing", async () => {
  const p = pressPage({ covered: 1e9 });
  await assert.rejects(clickSettled(p, "[data-test] button", "Go", 800), (e) => {
    assert.match(e.message, /\[data-test\] button "Go" standing still and under the pointer/);
    assert.match(e.message, /li\[data-sonner-toast\]/);
    return true;
  });
  assert.equal(p.presses.length, 0);
});

/** A flash image kept here, as `makePhone` is given it. */
const KEPT = { key: "dies/zz-0100/r3/final.nor", model: "Demo Phone", product: "ZZ-1" };

/** A fake page on `KEPT`'s model, its module loading for the first `loading` reads of its state (the image listed with
 *  its slot not known, `slot` once it is loaded). The phone it makes is listed with `cardSlot(reads)`, `reads` counted
 *  since it was made. `made` holds, for each phone made, whether the module was loaded. */
function modelPage({ loading = 0, slot = true, cardSlot = () => ({ card: 32 << 20 }) } = {}) {
  let reads = 0;
  let since = null;
  const made = [];
  const loaded = () => reads > loading;
  return {
    made,
    eval: async (expr) => {
      if (expr.startsWith("window.__ngfxe.make(")) {
        made.push(loaded());
        since = 0;
        return "phone:made";
      }
      assert.equal(expr, "window.__ngfxe ? window.__ngfxe.state() : null");
      reads += 1;
      if (since !== null) since += 1;
      return {
        route: "model",
        flow: { product: KEPT.product, error: null },
        dspBusy: !loaded(),
        firmwareImages: [{ ...KEPT, card_slot: loaded() ? slot : null }],
        phones: since === null ? [] : [{ key: "phone:made", name: "Made", card_slot: cardSlot(since) }],
        diag: { notices: since === null ? [] : [{ at: 1, text: "Created Made", error: false }] },
      };
    },
  };
}

test("a phone is made once its module has listed the image, not before: it has its memory card", async () => {
  const p = modelPage({ loading: 4 });
  const made = await makePhone(p, KEPT);
  assert.deepEqual(p.made, [true]);
  assert.deepEqual(made.card_slot, { card: 32 << 20 });
});

test("a memory card listed a moment after its phone is waited for", async () => {
  const p = modelPage({ cardSlot: (reads) => (reads > 3 ? { card: 32 << 20 } : {}) });
  assert.deepEqual((await makePhone(p, KEPT)).card_slot, { card: 32 << 20 });
});

test("a phone made with its memory card's slot empty, or listed with none, fails saying so and the page's notices", async () => {
  for (const cardSlot of [() => ({}), () => null]) {
    await assert.rejects(
      makePhone(modelPage({ cardSlot }), KEPT),
      /^Error: Made was made without a memory card: the Demo Phone has a slot.*\["Created Made"\]/,
    );
  }
});

test("a phone of a model without a memory card's slot is made with no question of a card", async () => {
  const p = modelPage({ slot: false, cardSlot: () => null });
  assert.equal((await makePhone(p, KEPT)).card_slot, null);
  assert.deepEqual(p.made, [true]);
});
