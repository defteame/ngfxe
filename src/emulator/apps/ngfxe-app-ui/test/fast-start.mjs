// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `fast-start` scene: *Fast start* in a phone's Configuration, on the die's phone. The phone is started as ever
// twice (the first start fills the start-up cache), then twice with the box ticked. A key pressed at once brings the first
// of these to its own speed. The first forty seconds of the other take less of the clock on a computer faster than the
// phone, every sound of its start is heard as in the start as ever, whole and without a gap, and it goes on at its own
// speed. On such a computer every one of the starts plays each sound in one piece. The driver's rows (`TraceRow`, a tenth of a second each) say how the phone's time went beside the clock's; a tap
// behind the sound's worklet, before the page's volume, what is heard. The page and the die's phone are the harness's (`h`).
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { configure, guestMs, key, PHONE_KEYS, powerOn, saveConfig, setOption, state, stop } from "./drive.mjs";

/** How long each start is followed, the phone's ms: past every phone's tune and its idle screen. */
const FOLLOWED_MS = 40_000;
/** The last of it, by when a phone is at its own speed. */
const AFTER_MS = 5_000;
/** The phone's ms by which its tune is over (the 6600's, the latest, ends at 19,500): a sound after it is a message's, which
 *  comes when the network has it. */
const TUNE_MS = 22_000;
/** What a sound is to the driver: samples above this mark, of a full scale of 1 (`takes::FLOOR`), its faint beginning and
 *  end too, until it is quiet for so long, s (`start::QUIET_US`). */
const MARKS = { heard: 32 / 32768, quiet: 0.5 };
/** What is over the mark for less than this, ms, is no sound: a peak that just reaches the mark is over it in one start and
 *  not in the next, by where the output's own samples fall. */
const PEAK_MS = 1;
/** And in the driver's rows: a sound reaches this level, of 32,768 (`sound_ring::QUIET`). */
const LOUD = 256;
/** The queue a page keeps before a sound, ms (`ngfxe_app_proto`'s `sound_ring`), and a target's worth of silence. */
const QUEUE_MS = 1600;
/** How far what is heard of a start may be from what is heard of the starts as ever: a hundredth, and as many ms at least.
 *  The clocks of the page and the phone differ a little. */
const NEAR = 0.01;
const NEAR_MS = 20;
/** How far from the phone's own speed it may be afterwards, and a computer that keeps up. */
const PACE = 0.04;
/** A computer that takes this much longer than the phone for a start as ever, ms, is slower than the phone: a fast start
 *  need not be sooner over there. */
const SLOWER_MS = 1000;

/** Takes the `samples` an output `o` played next into what is heard of a start, `s`: each sound from its first sample above
 *  the mark to its last, the rests and gaps between them too (`lasted`), those samples alone (`played`), and how long it was
 *  quiet before it (`rest`), ms. A gap adds to the first, a missing part takes from the first two. It runs in the page. */
export function hear(s, o, samples, sampleRate, marks) {
  const ms = 1000 / sampleRate;
  for (const v of samples) {
    o.quiet++;
    if (Math.abs(v) <= marks.heard) continue;
    if (o.quiet > marks.quiet * sampleRate) {
      o.sound = { lasted: ms, played: ms, rest: s.heard.length ? (o.quiet - 1) * ms : 0 };
      s.heard.push(o.sound);
    } else {
      o.sound.lasted += o.quiet * ms;
      o.sound.played += ms;
    }
    o.quiet = 0;
  }
}

/** What is seen and heard of the start that runs, `window.__start`: the driver's rows, `[clock ms, phone's ms, loudest
 *  sample]`, a report holding three seconds of them; and the sounds the page's output played by the end of the tune
 *  ([`hear`]), every sample of it looked at once. `missed` are the ms of the output nobody looked at, where the page stood
 *  still for longer than its analyser holds. */
const TAP = `(() => {
  const hear = ${hear.toString()};
  const outputs = [];
  const connect = AudioNode.prototype.connect;
  AudioNode.prototype.connect = function (to, ...rest) {
    const made = connect.call(this, to, ...rest);
    if (this instanceof AudioWorkletNode && !rest[0] && !outputs.some((o) => o.node === this)) {
      const look = this.context.createAnalyser();
      look.fftSize = 32768;
      connect.call(this, look);
      outputs.push({ node: this, look, at: this.context.currentTime, last: new Float32Array(look.fftSize), quiet: Infinity });
    }
    return made;
  };
  // each start has a worklet of its own; the one before may still play the end of its queue
  window.__fresh = () => {
    outputs.length = 0;
    window.__start = { rows: [], heard: [], missed: 0, until: Infinity };
  };
  window.__fresh();
  setInterval(() => {
    const s = window.__start;
    const { rows } = s;
    for (const r of window.__ngfxe?.state?.()?.core?.stats?.rows ?? [])
      if (!(r.t / 1000 <= rows.at(-1)?.[0])) rows.push([r.t / 1000, r.g / 1000, r.level]);
    // the page plays its queue to the end after the phone went on
    if (rows.at(-1)?.[1] < ${String(TUNE_MS)}) s.until = performance.now() + ${String(QUEUE_MS)};
    for (const o of outputs) {
      const { currentTime, sampleRate } = o.node.context;
      const passed = Math.max(0, Math.round((currentTime - o.at) * sampleRate));
      const fresh = Math.min(passed, o.last.length);
      o.at = currentTime;
      if (fresh === 0 || performance.now() > s.until) continue;
      s.missed += (1000 * (passed - fresh)) / sampleRate;
      o.quiet += passed - fresh;
      o.look.getFloatTimeDomainData(o.last);
      hear(s, o, o.last.subarray(-fresh), sampleRate, ${JSON.stringify(MARKS)});
    }
  }, 100);
})();`;

/** The rows of the last start alone: the core's report is the one before's until the first of its own. */
export function lastStart(rows) {
  let from = 0;
  for (let i = 1; i < rows.length; i++) if (rows[i][1] < rows[i - 1][1]) from = i;
  return rows.slice(from);
}

/** The sounds `heard` of a start, but for peaks. */
export const soundsOf = (heard) => heard.filter((s) => s.played >= PEAK_MS);

/** What is `heard` of a start of which the phone made `made` sounds, ms: how long they lasted, and how much of that was more
 *  than quiet. A gap of half a second makes two of one: with more sounds than the phone made, the shortest rests between
 *  them are gaps, and count. */
export function sumOf(heard, made = Infinity) {
  const sounds = soundsOf(heard);
  const sum = (part) => sounds.reduce((ms, s) => ms + s[part], 0);
  const rests = sounds.slice(1).map((s) => s.rest);
  const gaps = rests.sort((a, b) => a - b).slice(0, Math.max(0, sounds.length - made));
  return { lasted: sum("lasted") + gaps.reduce((ms, gap) => ms + gap, 0), played: sum("played") };
}

/** The sounds of a start's tune as the phone made them, by its `rows`: how many, and how long they lasted, ms of its own
 *  time, at least and at most, for a row says what it holds, not where in it. */
export function madeOf(rows) {
  const runs = [];
  for (let i = 1; i < rows.length; i++) {
    if (rows[i][2] <= MARKS.heard * 32768 || rows[i][1] > TUNE_MS) continue;
    const last = runs.at(-1);
    if (last && rows[i - 1][1] - rows[last.to][1] <= 1000 * MARKS.quiet) last.to = i;
    else runs.push({ from: i, to: i });
  }
  const sounds = runs.filter(({ from, to }) => rows.slice(from, to + 1).some((r) => r[2] >= LOUD));
  const sum = (part) => sounds.reduce((ms, s) => ms + part(s), 0);
  return {
    sounds: sounds.length,
    least: sum(({ from, to }) => Math.max(0, rows[to - 1][1] - rows[from][1])),
    most: sum(({ from, to }) => rows[to][1] - rows[from - 1][1]),
  };
}

/** Whether as much was heard of a start as of those `ever`:
 *  - `played`: as much of its sounds as in any of those, for a computer slower than the phone may leave out a faint
 *    beginning;
 *  - `lasted`: no longer, for that adds up the gaps, than those did on this computer in the same run, nor, unless it is
 *    `slower` than the phone, than the phone can have made the sounds (`made`): in step the page may tear a tune's faint
 *    beginning off; and no shorter than those and `another` start at the phone's own speed. Where these have gaps, and so
 *    differ from each other or lasted longer than the phone made them, as long as it made them. */
export function heardAs(start, ever, another, made, slower = false) {
  const most = (part) => Math.max(...ever.map((e) => e[part]));
  const off = (part) => Math.max(NEAR_MS, NEAR * most(part));
  const lasted = [another, ...ever].map((e) => e.lasted);
  const least = Math.min(...lasted);
  const gaps = least > made.most || Math.max(...lasted) - least > off("lasted");
  const longest = slower ? most("lasted") : Math.min(most("lasted"), made.most);
  return {
    played: start.played > 0 && start.played >= most("played") - off("played"),
    lasted: start.lasted <= longest + off("lasted") && start.lasted >= (gaps ? made.least : least) - off("lasted"),
  };
}

/** How fast the phone's time went in `rows`, against the clock's. */
export function paceOf(rows) {
  const [t0, g0] = rows[0];
  const [t1, g1] = rows.at(-1);
  return (g1 - g0) / (t1 - t0);
}

export async function fastStart(h) {
  const { b, p, errors } = await h.page({ dsp: null });
  /** The phone `name` started and followed, `then` done once it runs. */
  const start = async (name, then = null) => {
    await p.eval("void window.__fresh()");
    await powerOn(p, 1, name);
    if (then) await then();
    await until(async () => (await guestMs(p)) >= FOLLOWED_MS, 300_000, `${name}'s first ${String(FOLLOWED_MS)} ms`);
    const rows = lastStart(await p.eval("window.__start.rows")).filter(([, g]) => g <= FOLLOWED_MS);
    const { heard, missed } = await p.eval("window.__start");
    const s = await state(p);
    await stop(p);
    return {
      took: Math.round(rows.at(-1)[0] - rows[0][0]),
      heard,
      missed: Math.round(missed),
      after: paceOf(rows.filter(([, g]) => g >= FOLLOWED_MS - AFTER_MS)),
      unlimited: s.phone.fast,
      rows: rows.map((r) => r.map(Math.round)),
    };
  };
  const box = async (name, on) => {
    await configure(p, name);
    await setOption(p, "fast_start", on);
    await saveConfig(p);
  };
  try {
    // before any phone starts, so before the page makes its sound; no preloaded script: Firefox's driver has none
    await p.eval(`(() => { ${TAP} return true; })()`);
    const { name } = await h.importDie(p);
    const first = await start(name);
    const ever = await start(name);
    await box(name, true);
    // a key as the phone starts: at its own speed from there. This start is the page's third, which on an 8310 takes longer
    // than those before and after it with the box off too, so the start timed against the second is the fourth
    let pressed = null;
    const keyed = await start(name, async () => {
      await key(p, PHONE_KEYS["5"], true);
      await sleep(200);
      await key(p, PHONE_KEYS["5"], false);
      pressed = await guestMs(p);
    });
    const fast = await start(name);
    /** The pace of a start from the time that key was let go on; in the start as ever, of the same stretch. */
    const fromKey = (r) => paceOf(r.rows.filter(([, g]) => g >= pressed && g < pressed + AFTER_MS));
    const afterKey = fromKey(keyed);
    await box(name, false);
    const own = (pace) => Math.abs(pace - 1) <= PACE;
    const starts = [first, ever, keyed, fast];
    const made = madeOf(ever.rows);
    for (const s of starts) Object.assign(s, sumOf(s.heard, made.sounds));
    const isSlower = (s) => s.took > FOLLOWED_MS + SLOWER_MS;
    const slower = isSlower(ever);
    const checks = {
      ...heardAs(fast, [first, ever], keyed, made, slower),
      // a gap of half a second makes two sounds of one
      one_piece: starts.every((s) => isSlower(s) || soundsOf(s.heard).length <= made.sounds),
      // every sample of the output was looked at
      all_looked_at: starts.every((s) => s.missed === 0),
      sooner: fast.took < ever.took || slower,
      own_speed_after: own(fast.after) || fast.after >= ever.after - PACE,
      own_speed_after_a_key: afterKey <= Math.max(1, fromKey(ever)) + PACE,
      not_unlimited: fast.unlimited === false,
      no_errors: errors.length === 0,
    };
    const ok = Object.values(checks).every(Boolean);
    // the rows themselves only where a check failed
    const said = ({ rows, heard, ...start }) => ({
      ...start,
      heard: heard.map((s) => [s.rest, s.lasted, s.played].map(Math.round)),
      ...(ok ? {} : { rows }),
    });
    return {
      ok,
      checks,
      made,
      first: said(first),
      ever: said(ever),
      fast: said(fast),
      keyed: { ...said(keyed), pressed, afterKey },
      errors,
    };
  } finally {
    await b.close();
  }
}
