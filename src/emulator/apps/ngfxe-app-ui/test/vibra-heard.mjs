// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `vibra-heard` scene: the buzz lands with the phone's sound behind the sound's queue. e2e.mjs's helpers are
// given to `vibraScenes`.

import { until } from "../../../../../tools/browser/cdp.mjs";
import { wavSamples } from "./buzz-figures.mjs";
import { powerOn, untilMachine } from "./drive.mjs";

/** The machine time the scene waits for, ms: past the 6610i 04.40's start, whose vibra runs come with its tune's
 *  segments at about 19-24 s [C:run: the 6610i 04.40's runs that measured its vibra], at any host's pace. */
const PAST_THE_START_MS = 32000;
/** The machine time the second phase pauses and resumes at, ms: in the silence before the tune (its earlier sounds at
 *  about 3 and 6 s, the tune at about 18 s [C:run]). */
const REST_AT_MS = 12000;
/** The page's sound queue the scene sets: the browser's default, 1.5 s (`PAGE_DEFAULT`); the third phase's, none. */
const QUEUE_MS = 1500;
/** The probe's gap between two render quanta that ends a burst, ms: one render callback's quanta come back to back
 *  (Date.now() the same or 1 ms on), the next callback's a buffer later. */
const BURST_GAP_MS = 2;
/** Each pair's buzz minus melody, less the machine's spacing of that vibra start and its sound (`machineSpacing`: the
 *  vibra's start less the sound's, machine time), ms: the motor's spin-up to the onset threshold and a slice (4 ms).
 *  With the sink driving the motor the pairs measured a median of -2 ms (-5 to +1), the machine's spacing 12-16 ms
 *  [C:run]; without it, every pair at this queue was 1490-1565 ms ahead [C:run]. */
const PAIR_MIN_MS = -30;
const PAIR_MAX_MS = 30;
/** The pairs' rhythm against the machine's (the root of the squared pair-to-pair changes of each pair less its machine
 *  spacing), ms at most: both ride one sound stream, so their spacing is the machine's time whatever its pace (4-6 ms
 *  measured [C:run]). */
const MISFIT_MS = 15;
/** A sound's start in the machine: its status's sound on (anything audible on its mixer) after this long off, ms, as
 *  the melody's onsets are taken on the sink's output (`tapScript`: 300 ms quiet). */
const SOUND_QUIET_MS = 300;
/** How far from a vibra start its sound's start may be in the machine's time, ms, to be its own. */
const SOUND_NEAR_MS = 1000;
/** A buzz onset after the sink's motor onset, ms: the motor's spin-up to the buzz's threshold (11-13 ms measured
 *  [C:run]). */
const AFTER_MOTOR_MS = 30;
/** The page's heard moment (`onVibraHeard`'s `at`) against the sink's motor onset on the page's clock, ms either way:
 *  the page's mapping of the context's clock to its own (0 ms measured [C:run]). */
const HEARD_MS = 20;
/** A dropout inside a run: the buzz silent this long, ms, then loud again, while the sink's motor spins up or runs (a
 *  set let go after its onset and another woken behind it: 29 ms in a run where the sink did not pass the ons on
 *  [C:run]); the turn's period at full speed is 6.3 ms. */
const GAP_MS = 15;
/** The sink's motor speed past which, rising or steady, it is in a run (it stays below for its first 11 ms). */
const IN_RUN_SPEED = 0.3;
/** The sound's minimum lead over the machine's word at the vibra's starts in the second phase, ms: the tune's start
 *  queued afresh after the rest (the queue's 1.5 s), less the status's interval (250 ms) and a drain margin. */
const FULL_LEAD_MS = 1100;
/** The buzz level the page keeps (`../src/store/feel.ts`'s `BUZZ_LEVEL_KEY`), dB: set where the scene is given one,
 *  else the app's default. */
const BUZZ_LEVEL_KEY = "ngfxe.vibra.buzz.level";
/** The buzz's onset loudness at the model's own level (0 dB), scaled by the level's gain as it plays, so an onset is
 *  the same point of the buzz's rise at every level (a quieter buzz is no later). */
const BUZZ_THRESHOLD = 0.005;

/** The tap, before the page's scripts: the sound queue set, and the buzz level where `level` (dB) is given. Every 10
 *  ms, against one reading of the context's clock (read apart, two analysers were often a render callback, about 45 ms,
 *  apart), it reads analysers on the sink's output (the phone's sound: its first loud sample after 300 ms quiet), the
 *  sink's motor output (its speed: out of 100 ms at rest) and the buzz's node (its first sample out of 100 ms silence,
 *  `BUZZ_THRESHOLD` times the level's gain), each onset on the context's clock and the page's. It also records the
 *  dropouts in a run (`GAP_MS`, `IN_RUN_SPEED`), the level's gain, each vibra change in the page's state with the
 *  sink's fill (16 kHz samples: the sound's lead), each pacing report, each buzz set woken, and the context's output
 *  latency. With `probe`, a worklet node records each render quantum's Date.now() and frame (its module is a blob,
 *  which the page's policy refuses; the driver sets that aside for this phase). The queue is `queueMs`. */
const tapScript = (level, queueMs = QUEUE_MS, probe = false) => `(() => {
  try { localStorage.setItem("ngfxe.audioQueue", "${queueMs}"); } catch {}
  ${level === null ? "" : `try { localStorage.setItem("${BUZZ_LEVEL_KEY}", "${level}"); } catch {}`}
  const tap = (window.__vibraTap = { sink: null, out: null, melody: [], buzz: [], motor: [], gaps: [], runs: 0, said: [], reports: [], sets: [], setsAt: [], lat: [], levelGain: null, rms: { n: 0, buzz: 0, ring: 0 }, probeError: null });
  // the probe: each of its render quanta's Date.now() and frame, kept on the audio thread, given back when asked
  const startProbe = (c) => {
    const src = "registerProcessor('vibra-probe', class extends AudioWorkletProcessor { constructor() { super(); this.t = []; this.f = []; this.port.onmessage = () => this.port.postMessage({ t: this.t, f: this.f }); } process() { if (this.t.length < 400000) { this.t.push(Date.now()); this.f.push(currentFrame); } return true; } });";
    const url = URL.createObjectURL(new Blob([src], { type: "text/javascript" }));
    c.audioWorklet.addModule(url).then(() => {
      const node = new AudioWorkletNode(c, "vibra-probe");
      const mute = c.createGain();
      mute.gain.value = 0;
      connect.call(node, mute);
      connect.call(mute, c.destination);
      window.__vibraProbe = node;
    }).catch((e) => { tap.probeError = String(e); });
  };
  const connect = AudioNode.prototype.connect;
  const watched = [];
  const by = {};
  let ctx = null;
  // an analyser read for onsets past \`threshold\` -- times \`gain\`'s value as it plays, where one is given
  const watch = (an, kind, threshold, quietMs, gain = null) => {
    an.fftSize = 2048;
    const w = { an, kind, threshold, gain, th: threshold, quietMs, buf: new Float32Array(an.fftSize), quietSince: -Infinity, loud: false };
    watched.push(w);
    by[kind] = w;
  };
  const run = { prev: 0, silent: 0, loud: false };
  let lastEnd = -1;
  setInterval(() => {
    if (ctx === null || watched.length === 0) return;
    // one reading of the clock for every analyser: their windows are the same render's
    const end = ctx.currentTime;
    if (end === lastEnd) return;
    const ts = ctx.getOutputTimestamp?.();
    const rate = ctx.sampleRate;
    const n = 2048;
    const span = Math.min(n, Math.round((end - (lastEnd < 0 ? end - n / rate : lastEnd)) * rate));
    for (const w of watched) {
      w.th = w.threshold * (w.gain ? w.gain.value : 1);
      w.an.getFloatTimeDomainData(w.buf);
      for (let i = n - span; i < n; i++) {
        const t = end - (n - i) / rate;
        if (Math.abs(w.buf[i]) >= w.th) {
          if (!w.loud && t - w.quietSince >= w.quietMs / 1000) {
            const page = ts && ts.performanceTime > 0 ? ts.performanceTime + (t - ts.contextTime) * 1000 : null;
            tap[w.kind].push([t * 1000, page]);
          }
          w.loud = true;
        } else {
          if (w.loud) w.quietSince = t;
          w.loud = false;
        }
      }
    }
    // the buzz's dropouts inside a run of the sink's motor
    const m = by.motor;
    const b = by.buzz;
    if (m && b) {
      for (let i = n - span; i < n; i++) {
        const speed = m.buf[i];
        const inRun = speed >= ${IN_RUN_SPEED} && speed >= run.prev - 1e-6;
        run.prev = speed;
        // the buzz's loudness and the phone's sound's (the sink's output, the ring) over the same samples of a run
        if (inRun) {
          const ring = by.melody ? by.melody.buf[i] : 0;
          tap.rms.n++;
          tap.rms.buzz += b.buf[i] * b.buf[i];
          tap.rms.ring += ring * ring;
        }
        if (!inRun) {
          run.silent = 0;
          run.loud = false;
        } else if (Math.abs(b.buf[i]) >= b.th) {
          if (run.loud && run.silent >= (${GAP_MS} * rate) / 1000) {
            const t = end - (n - i) / rate;
            tap.gaps.push([(t - run.silent / rate) * 1000, (run.silent / rate) * 1000]);
          }
          if (!run.loud) tap.runs++;
          run.silent = 0;
          run.loud = true;
        } else {
          run.silent++;
        }
      }
    }
    // the buzz's level as it plays (its gain)
    if (by.buzz?.gain) tap.levelGain = by.buzz.gain.value;
    // the context's clock ahead of its output (what a state heard waits for at the output)
    if (ts && ts.performanceTime > 0 && tap.lat.length < 4000) tap.lat.push((end - ts.contextTime) * 1000);
    lastEnd = end;
  }, 10);
  // the buzz's sets: each start of its turn (the one source with a periodic wave), on the context's clock
  const wave = OscillatorNode.prototype.setPeriodicWave;
  OscillatorNode.prototype.setPeriodicWave = function (...a) {
    this.__vibraTurn = true;
    return wave.apply(this, a);
  };
  const start = AudioScheduledSourceNode.prototype.start;
  AudioScheduledSourceNode.prototype.start = function (when, ...rest) {
    if (this.__vibraTurn) {
      tap.sets.push(Math.max(typeof when === "number" ? when : 0, this.context.currentTime) * 1000);
      tap.setsAt.push(Date.now());
    }
    return start.call(this, when, ...rest);
  };
  // the machine's vibra as the page's state says it, each change: the page's clock, on, the sink's fill; and each
  // report of the core's pacing: the page's clock, the machine's time (ms), the longest gap between slices since the
  // report before (us), the re-anchors and the underruns so far
  let vibra = null;
  let reported = null;
  setInterval(() => {
    try {
      const s = window.__ngfxe?.state?.();
      const d = s?.core?.stats?.driver;
      if (d && d.host_us !== reported) {
        reported = d.host_us;
        tap.reports.push([performance.now(), Math.round(d.guest_us / 1000), d.gap_max_us, d.reanchors, d.audio?.underrun_events ?? null]);
      }
      const v = s?.phone?.vibra ?? null;
      if (v === vibra) return;
      vibra = v;
      if (v !== null) tap.said.push([performance.now(), v, d?.audio?.fill ?? null]);
    } catch {}
  }, 20);
  AudioNode.prototype.connect = function (dest, ...rest) {
    const r = connect.call(this, dest, ...rest);
    const output = rest[0] ?? 0;
    if (typeof AudioWorkletNode !== "undefined" && this instanceof AudioWorkletNode && output === 0 && !tap.sink && dest instanceof AudioNode) {
      tap.sink = this;
      tap.out = dest;
      ctx = this.context;
      const sound = ctx.createAnalyser();
      connect.call(this, sound, 0);
      watch(sound, "melody", 0.01, 300);
      // the sink's motor: its second output's first channel, the speed
      if (this.numberOfOutputs > 1) {
        const split = ctx.createChannelSplitter(2);
        connect.call(this, split, 1);
        const motor = ctx.createAnalyser();
        connect.call(split, motor, 0);
        watch(motor, "motor", 0.001, 100);
      }
      ${probe ? "startProbe(ctx);" : ""}
    } else if (tap.out !== null && dest === tap.out && this !== tap.sink && !this.__vibraTapped) {
      this.__vibraTapped = true;
      const buzz = this.context.createAnalyser();
      connect.call(this, buzz, 0);
      // the buzz's last node is its level (a gain): its onsets measured against that level
      watch(buzz, "buzz", ${BUZZ_THRESHOLD}, 100, this instanceof GainNode ? this.gain : null);
    }
    return r;
  };
})();`;

/** The buzz's onsets paired with the melody's segments they go with: the run of consecutive melody onsets within 3 s
 *  of the buzz's whose spacing best matches theirs (the vibra's runs and the tune's segments keep one rhythm), and the
 *  root of their spacings' squared differences (`misfit`, ms). */
export function pairByRhythm(buzz, melody) {
  const m = melody.filter((t) => buzz.length > 0 && t >= buzz[0] - 3000 && t <= buzz.at(-1) + 3000);
  let best = null;
  for (let s = 0; s + buzz.length <= m.length; s++) {
    let cost = 0;
    for (let k = 1; k < buzz.length; k++) cost += (m[s + k] - m[s + k - 1] - (buzz[k] - buzz[k - 1])) ** 2;
    if (best === null || cost < best.cost) best = { s, cost };
  }
  if (best === null) return { pairs: [], misfit: null };
  return {
    pairs: buzz.map((t, k) => ({ buzz: t, melody: m[best.s + k], ms: Math.round(t - m[best.s + k]) })),
    misfit: Math.round(Math.sqrt(best.cost)),
  };
}

/** Each vibra start the machine made, in order (not the state the phone came with), with its sound's start: their
 *  machine times from its status's changes (the page's `edges()`, never the page's clocks). The sound's start is its
 *  status's sound on after `SOUND_QUIET_MS` or more off, the nearest within `SOUND_NEAR_MS` (null: none); `spacing_ms`
 *  is the vibra's start less the sound's (null without one); `vibra` and `sound` are the two changes with their pacing
 *  figures. */
export function machineSpacing(edges) {
  const starts = [];
  let offAt = -Infinity;
  for (const e of edges.filter((x) => x.what === "sound")) {
    if (e.on && e.guest_ms - offAt >= SOUND_QUIET_MS) starts.push(e);
    if (!e.on) offAt = e.guest_ms;
  }
  return edges
    .filter((x) => x.what === "vibra" && x.on && !x.first)
    .map((v) => {
      let sound = null;
      for (const s of starts) {
        const d = Math.abs(s.guest_ms - v.guest_ms);
        if (d <= SOUND_NEAR_MS && (sound === null || d < Math.abs(sound.guest_ms - v.guest_ms))) sound = s;
      }
      return { vibra: v, sound, spacing_ms: sound === null ? null : v.guest_ms - sound.guest_ms };
    });
}

/** The core's pacing around a page-clock moment `at` (ms), from the last report before `at - 500` to the last before
 *  `at + 2500`: the longest gap between two slices in that stretch (ms), and the re-anchors and underruns at its ends.
 */
function pacingAround(reports, at) {
  const before = reports.filter(([t]) => t < at - 500).at(-1) ?? null;
  const within = reports.filter(([t]) => t >= at - 500 && t < at + 2500);
  const last = within.at(-1) ?? before;
  const gaps = within.map(([, , gap]) => gap).filter((g) => typeof g === "number");
  return {
    gap_max_ms: gaps.length === 0 ? null : Math.round(Math.max(...gaps) / 100) / 10,
    reanchors: [before?.[3] ?? null, last?.[3] ?? null],
    underruns: [before?.[4] ?? null, last?.[4] ?? null],
  };
}

/** The buzz alone rendered offline (`window.__ngfxe.buzz`: three 0.6 s runs, 0.4 s apart, from 0.1 s, as the haptics
 *  row has it) at each of `dbs`: its RMS over the first run, and each level against the first in dB, as the buzz's
 *  graph applies it. */
const OFFLINE_EDGES = [0.1, 0.7, 1.1, 1.7, 2.1, 2.7];
async function offlineLevels(p, dbs) {
  const out = [];
  for (const db of dbs) {
    const x = wavSamples(
      Buffer.from(await p.eval(`window.__ngfxe.buzz(3, ${JSON.stringify(OFFLINE_EDGES)}, ${db})`), "base64"),
    );
    const [a, b] = [Math.round(OFFLINE_EDGES[0] * 48000), Math.round(OFFLINE_EDGES[1] * 48000)];
    let s = 0;
    for (let i = a; i < b; i++) s += x[i] * x[i];
    out.push({ db, rms: Math.sqrt(s / (b - a)) });
  }
  return out.map((o) => ({
    db: o.db,
    rms: Math.round(o.rms * 1e6) / 1e6,
    vs_first_db: Math.round(200 * Math.log10(o.rms / out[0].rms)) / 10,
  }));
}

/** The audio thread as the probe saw it (`tapScript`'s: each render quantum's Date.now() `t` and frame `f`, at `rate`):
 *  its bursts (quanta rendered back to back; a gap of `BURST_GAP_MS` or more ends one), their quanta and length (ms) at
 *  the median, the 95th percentile and the most, and the gaps between them; and for each wake (Date.now() of a set's
 *  start), the frame of the first quantum rendered at or after it. */
export function probeFigures(probe, rate) {
  const { t, f } = probe;
  const quanta = [];
  const gaps = [];
  let from = 0;
  for (let i = 1; i <= t.length; i++) {
    if (i === t.length || t[i] - t[i - 1] >= BURST_GAP_MS) {
      quanta.push(i - from);
      if (i < t.length) gaps.push(t[i] - t[i - 1]);
      from = i;
    }
  }
  const at = (a, q) => {
    const s = [...a].sort((x, y) => x - y);
    return s.length === 0 ? null : s[Math.min(s.length - 1, Math.floor(q * s.length))];
  };
  const ms = (n) => (n === null ? null : Math.round(((n * 128) / rate) * 10000) / 10);
  const [q50, q95, qMax] = [at(quanta, 0.5), at(quanta, 0.95), at(quanta, 1)];
  return {
    quanta: t.length,
    bursts: quanta.length,
    burst_quanta: [q50, q95, qMax],
    burst_ms: [ms(q50), ms(q95), ms(qMax)],
    gap_ms: [at(gaps, 0.5), at(gaps, 0.95), at(gaps, 1)],
    /** The frame of the first quantum rendered at or after Date.now() `w`; null past the last. */
    landsAt: (w) => {
      for (let i = 0; i < t.length; i++) if (t[i] >= w) return f[i];
      return null;
    },
  };
}

/** For each of `onsets` (ms), the last of `before` at most 5 ms after it: the difference, ms, or null where none. */
function afterLast(onsets, before) {
  return onsets.map((t) => {
    const b = before.filter((x) => x <= t + 5).at(-1);
    return b === undefined ? null : Math.round(t - b);
  });
}

/** The label of a run with a latency hint: what it stands in for, and what it is not. */
const STAND_IN = "a larger output buffer on this host, not a phone";
/** The label of the control's queue-off phase: no probe on its audio thread, the page's policy as it is. */
const CONTROL = "control: no probe";
/** The label of the queue-off phase's pairs and set start: printed, not held. */
const MEASURED = "a measurement, not held: with the queue off there is no cushion by design";

/** The scenes, over e2e.mjs's helpers (`page`, `importDie`): the buzz at `buzzLevel` (dB; null: the default); the
 *  page's context made with the output latency hint `latencyHint` (seconds; null: interactive), labelled `STAND_IN`;
 *  `probe` false runs the queue-off phase without its probe (the control). */
export function vibraScenes({ page, importDie, buzzLevel = null, latencyHint = null, probe: probeOn = true }) {
  /** One phase: its own page, the die imported, the phone at real time. `kind`: `"rested"` (paused and resumed at
   *  `REST_AT_MS`, in the silence before the tune, so the tune's start queues afresh and the sound leads by the whole
   *  queue), `"left"` (as the host leaves it) or `"off"` (the page's queue off, the probe timing the audio thread
   *  against each set's wake). Waits past the start and until the queued sound has played; returns its figures and
   *  whether they hold. */
  async function phase(kind) {
    const rested = kind === "rested";
    const off = kind === "off";
    // the probe, and the page's policy set aside for it, in the queue-off phase only, and not in the control
    const probing = off && probeOn;
    const queueMs = off ? 0 : QUEUE_MS;
    const { b, p, errors } = await page({
      dsp: null,
      preload: tapScript(buzzLevel, queueMs, probing),
      bypassCsp: probing,
    });
    try {
      // the context made from here on with the stand-in's hint, before the phone (its sound) asks for one
      const hint = latencyHint === null ? null : await p.eval(`window.__ngfxe.audioLatency(${latencyHint})`);
      await importDie(p);
      await powerOn(p, 1);
      let restedAt = null;
      if (rested) {
        await untilMachine(
          p,
          (s) => ((s?.phone.guest_ms ?? 0) >= REST_AT_MS ? true : null),
          `${REST_AT_MS} ms of the machine's time`,
        );
        await p.eval("window.__ngfxe.runFor(0)");
        const paused = await until(
          async () => {
            const s = await p.eval("window.__ngfxe.state()");
            return s?.phone.paused ? s : null;
          },
          30000,
          "the machine paused",
        );
        restedAt = paused.phone.guest_ms;
        await p.eval("window.__ngfxe.resume()");
        await until(
          async () => ((await p.eval("window.__ngfxe.state()"))?.phone.paused === false ? true : null),
          30000,
          "the machine running again",
        );
      }
      await untilMachine(
        p,
        (s) => ((s?.phone.guest_ms ?? 0) >= PAST_THE_START_MS ? true : null),
        `${PAST_THE_START_MS} ms of the machine's time`,
      );
      // the queued sound played out, so the onsets the queue holds are heard too
      await until(
        async () => {
          const ctx = await p.eval("window.__vibraTap.sink ? window.__vibraTap.sink.context.currentTime : 0");
          const lastBuzz = await p.eval("window.__vibraTap.buzz.at(-1)?.[0] ?? 0");
          return ctx * 1000 > lastBuzz + 2 * QUEUE_MS ? true : null;
        },
        60000,
        "the queued sound played out",
      );
      const tap = await p.eval(
        "({ sink: !!window.__vibraTap.sink, melody: window.__vibraTap.melody, buzz: window.__vibraTap.buzz, motor: window.__vibraTap.motor, gaps: window.__vibraTap.gaps, runs: window.__vibraTap.runs, said: window.__vibraTap.said, reports: window.__vibraTap.reports, sets: window.__vibraTap.sets, setsAt: window.__vibraTap.setsAt, lat: window.__vibraTap.lat, levelGain: window.__vibraTap.levelGain, rms: window.__vibraTap.rms, probeError: window.__vibraTap.probeError, context: window.__vibraTap.sink ? { rate: window.__vibraTap.sink.context.sampleRate, base: window.__vibraTap.sink.context.baseLatency ?? null, output: window.__vibraTap.sink.context.outputLatency ?? null } : null, heard: window.__ngfxe.heard(), edges: window.__ngfxe.edges ? window.__ngfxe.edges() : null, queue: localStorage.getItem('ngfxe.audioQueue') })",
      );
      // the probe's quanta (queue-off phase), asked of its node on the audio thread
      const probed = probing
        ? await p.eval(
            "window.__vibraProbe ? new Promise((ok) => { window.__vibraProbe.port.onmessage = (e) => ok(e.data); window.__vibraProbe.port.postMessage(1); }) : null",
          )
        : null;
      const probe = probed && tap.context ? probeFigures(probed, tap.context.rate) : null;
      // the context's latencies as it played (seconds as ms, to a tenth)
      const ms1 = (s) => (typeof s === "number" ? Math.round(s * 10000) / 10 : null);
      const contextLatency = tap.context
        ? { base_ms: ms1(tap.context.base), output_ms: ms1(tap.context.output) }
        : null;
      // the buzz's level as it played, decibels to a tenth
      const levelDb = tap.levelGain > 0 ? Math.round(200 * Math.log10(tap.levelGain)) / 10 : null;
      // the buzz under the ring: their RMS over the same samples inside the runs (the sink's motor past `IN_RUN_SPEED`,
      // rising or steady), and the buzz's in dB under the ring's
      const rmsOf = (sum) => (tap.rms.n > 0 ? Math.sqrt(sum / tap.rms.n) : null);
      const buzzRms = rmsOf(tap.rms.buzz);
      const ringRms = rmsOf(tap.rms.ring);
      const underRing = buzzRms > 0 && ringRms > 0 ? Math.round(200 * Math.log10(buzzRms / ringRms)) / 10 : null;
      // in the first phase, the buzz offline at the model's own level, the default, and the level asked for
      const offline =
        kind !== "left"
          ? null
          : await offlineLevels(p, [...new Set([0, -10, ...(buzzLevel === null ? [] : [buzzLevel])])]);
      const loudness = {
        samples: tap.rms.n,
        buzz_rms: buzzRms === null ? null : Math.round(buzzRms * 100000) / 100000,
        ring_rms: ringRms === null ? null : Math.round(ringRms * 100000) / 100000,
        buzz_under_ring_db: underRing,
      };
      const buzz = tap.buzz.map(([t]) => t);
      const motor = tap.motor.map(([t]) => t);
      const { pairs, misfit } = pairByRhythm(
        buzz,
        tap.melody.map(([t]) => t),
      );
      // the machine's own spacing of each vibra start and its sound (machine time, never the page's clocks), the k-th
      // start the k-th buzz onset's; each pair less it, and the rhythm of what is left
      const machine = tap.edges === null ? [] : machineSpacing(tap.edges);
      const spacing = machine.map((m) => m.spacing_ms);
      const known = machine.length === pairs.length && spacing.every((s) => s !== null);
      const rel = known ? pairs.map((x, k) => x.ms - spacing[k]) : [];
      const misfitRel =
        rel.length < 2 ? null : Math.round(Math.sqrt(rel.slice(1).reduce((a, r, k) => a + (r - rel[k]) ** 2, 0)));
      // the core's pacing at and around each vibra start and its sound: tells a late sound from a machine that made it
      // late
      const r1 = (us) => (typeof us === "number" ? Math.round(us / 100) / 10 : null);
      const at = (e) =>
        e === null ? null : { gap_max_ms: r1(e.gap_max_us), reanchors: e.reanchors, underruns: e.underruns };
      const starts_machine = machine.map((m) => ({
        vibra_ms: m.vibra.guest_ms,
        sound_ms: m.sound?.guest_ms ?? null,
        spacing_ms: m.spacing_ms,
        at_vibra: at(m.vibra),
        at_sound: at(m.sound),
        around: pacingAround(tap.reports, m.vibra.at),
      }));
      // each pair raw and against the machine's spacing, side by side
      const pairFigures = pairs.map((x, k) => ({
        pair_ms: x.ms,
        spacing_ms: spacing[k] ?? null,
        less_spacing_ms: rel[k] ?? null,
      }));
      // the core's pacing recorded at each vibra change the machine said (not the state the phone came with) and at
      // each sound start paired with one: a live phone's core reports all three, so a null is a missing record
      const vibraChanges = tap.edges === null ? [] : tap.edges.filter((e) => e.what === "vibra" && !e.first);
      const recorded = [...vibraChanges, ...machine.map((m) => m.sound).filter((s) => s !== null)];
      const unrecorded = recorded.filter((e) => e.gap_max_us === null || e.reanchors === null || e.underruns === null);
      const afterMotor = afterLast(buzz, motor);
      // the buzz's set started at or before the sink's motor onset its onset follows: the motor drives it from its first
      // sample (negative: woken after it)
      const setAhead = buzz.map((t) => {
        const m = motor.filter((x) => x <= t + 5).at(-1);
        const set = tap.sets.filter((x) => x <= t).at(-1);
        return m === undefined || set === undefined ? null : Math.round(m - set);
      });
      // where each set's wake landed on the audio thread against its onset's frame (the probe's, the queue off): its
      // margin, ms (negative: the onset rendered before the wake landed)
      const margin =
        probe === null
          ? null
          : buzz.map((t) => {
              const m = motor.filter((x) => x <= t + 5).at(-1);
              const k = tap.sets.findLastIndex((x) => x <= t);
              const lands = m === undefined || k < 0 ? null : probe.landsAt(tap.setsAt[k]);
              const rate = tap.context.rate;
              return lands === null ? null : Math.round((((m / 1000) * rate - lands) / rate) * 10000) / 10;
            });
      const lat = [...tap.lat].sort((x, y) => x - y);
      const latency =
        lat.length === 0 ? null : [lat[0], lat[lat.length >> 1], lat.at(-1)].map((x) => Math.round(x * 10) / 10);
      // the page's heard moments against the motor onsets, both on the page's clock
      const ons = tap.heard.filter((e) => e?.on === true).map((e) => e.at);
      const heardVsMotor = tap.motor.map(([, page]) => {
        if (page === null || ons.length === 0) return null;
        const near = ons.reduce((x, y) => (Math.abs(y - page) < Math.abs(x - page) ? y : x));
        return Math.round(near - page);
      });
      // the sound's lead over the machine's word at each start (the k-th on said, the k-th heard), and the sink's
      // fill as each change was said (16 kHz samples, as ms)
      const starts = tap.said.filter(([, on]) => on);
      const lead = starts.map(([t], k) => (ons[k] === undefined ? null : Math.round(ons[k] - t)));
      const fill = tap.said.map(([, on, f]) => [on ? "on" : "off", f === null ? null : Math.round(f / 16)]);
      const gaps = tap.gaps.map(([t, ms]) => [Math.round(t), Math.round(ms)]);
      // each check holds over two onsets or runs at least (never over nothing) and says why where not
      const j = JSON.stringify;
      const checks = {
        sink: [
          tap.sink && tap.queue === String(queueMs),
          `the sink ${tap.sink ? "tapped" : "never tapped"}, the queue ${tap.queue} (${queueMs} asked for)`,
        ],
        // the queue-off phase's premise where it probes (not the control): the probe ran (its module loaded, its quanta
        // returned)
        probe: [
          !probing || (probe !== null && probe.quanta > 0),
          `the probe gave nothing${tap.probeError ? `: ${tap.probeError}` : " (its node never made, or its quanta never given back)"}`,
        ],
        // the scene's premise: the buzz heard at the level asked for (any at the app's default), its gain seen
        level: [
          levelDb !== null && (buzzLevel === null || Math.abs(levelDb - buzzLevel) <= 0.1),
          `the buzz's level ${levelDb === null ? "never seen" : `${levelDb} dB`}${buzzLevel === null ? " (the app's default)" : `, ${buzzLevel} dB asked for`}`,
        ],
        pairs: [
          pairs.length >= 2 &&
            known &&
            rel.every((ms) => ms >= PAIR_MIN_MS && ms <= PAIR_MAX_MS) &&
            misfitRel !== null &&
            misfitRel <= MISFIT_MS,
          `pairs ${j(pairs.map((x) => x.ms))} ms, their misfit ${misfit}; ` +
            (tap.edges === null
              ? "the page gives no edges(): the machine's spacing unknown"
              : !known
                ? `the machine's spacing unknown: ${machine.length} vibra start(s) for ${pairs.length} pair(s), spacing ${j(spacing)} (null: no sound's start within ${SOUND_NEAR_MS} ms of it)`
                : `the machine's spacing ${j(spacing)} ms (its vibra's start less its sound's), pair less spacing ${j(rel)} ms, their misfit ${misfitRel}: two or more, each pair less spacing ${PAIR_MIN_MS}..${PAIR_MAX_MS}, its misfit ${MISFIT_MS} at most`),
        ],
        // the core's pacing at each change the machine said: recorded, never a null printed in its place
        pacing: [
          tap.edges !== null && vibraChanges.length >= 2 && unrecorded.length === 0,
          tap.edges === null
            ? "the page gives no edges(): no pacing recorded at the vibra's changes"
            : vibraChanges.length < 2
              ? `${vibraChanges.length} change(s) of the vibra recorded: two at least`
              : `the core's pacing missing at ${j(unrecorded.map((e) => [e.what, e.on, e.guest_ms, e.gap_max_us, e.reanchors, e.underruns]))} ([what, on, machine ms, gap_max_us, reanchors, underruns]): all three recorded at every change`,
        ],
        after_motor: [
          buzz.length >= 2 &&
            afterMotor.length === buzz.length &&
            afterMotor.every((ms) => ms !== null && ms >= 0 && ms <= AFTER_MOTOR_MS),
          `the buzz ${j(afterMotor)} ms after each motor onset: two onsets or more, each 0..${AFTER_MOTOR_MS}`,
        ],
        heard: [
          heardVsMotor.length >= 2 && heardVsMotor.every((ms) => ms !== null && Math.abs(ms) <= HEARD_MS),
          `heard ${j(heardVsMotor)} ms from each motor onset: two or more, each within ${HEARD_MS}`,
        ],
        set_ahead: [
          buzz.length >= 2 && setAhead.length === buzz.length && setAhead.every((ms) => ms !== null && ms >= 0),
          `the buzz's set started ${j(setAhead)} ms before each motor onset (null: no start seen): two onsets or more, each 0 or more` +
            (probe === null
              ? ""
              : `; its wake landed ${j(margin)} ms before the onset's frame on the audio thread (the probe's margin), the audio thread's bursts ${j(probe.burst_quanta)} quanta (${j(probe.burst_ms)} ms) at the median, the 95th percentile and the most`),
        ],
        no_gap: [
          tap.runs >= 2 && gaps.length === 0,
          tap.runs < 2
            ? `the dropout watch saw ${tap.runs} run(s) of the sink's motor with the buzz loud: two at least`
            : `dropouts ${j(gaps)} (their start on the context's clock and length, ms): none`,
        ],
        // the second phase's own premise: the sound leads the machine's word at the vibra's starts by the queue; unmet,
        // the phase fails
        ring: [
          !rested || (lead.length >= 2 && lead.every((ms) => ms !== null && ms >= FULL_LEAD_MS)),
          `the rested phase's premise unmet: the sound's lead over the machine's word at its starts ${j(lead)} ms, two or more, each ${FULL_LEAD_MS} at least`,
        ],
        errors: [errors.length === 0, `the page's errors: ${j(errors).slice(0, 300)}`],
      };
      // the queue off has no cushion by design: there the pairs and the set's start are a measurement, printed with
      // their figures and not held; what a person hears (the buzz after the motor), the heard moment and the dropouts
      // are held
      const measured = off ? { pairs: checks.pairs, set_ahead: checks.set_ahead } : null;
      if (off) {
        delete checks.pairs;
        delete checks.set_ahead;
      }
      const failed = Object.keys(checks).filter((k) => !checks[k][0]);
      return {
        phase: rested
          ? "rested before the tune"
          : off
            ? "the queue off, as the host leaves it"
            : "as the host leaves it",
        ok: failed.length === 0,
        failed,
        why: failed.map((k) => checks[k][1]),
        ...(off && !probing ? { run: CONTROL } : {}),
        measurement:
          measured === null
            ? null
            : {
                label: MEASURED,
                pairs_within_bounds: measured.pairs[0],
                pairs: measured.pairs[1],
                set_ahead_all_at_least_0: measured.set_ahead[0],
                set_ahead: measured.set_ahead[1],
              },
        queue_ms: queueMs,
        latency_hint_s: hint,
        context_latency: contextLatency,
        probe:
          probe === null
            ? null
            : {
                quanta: probe.quanta,
                bursts: probe.bursts,
                burst_quanta: probe.burst_quanta,
                burst_ms: probe.burst_ms,
                gap_ms: probe.gap_ms,
              },
        wake_margin_ms: margin,
        rested_at_ms: restedAt,
        buzz_level_db: levelDb,
        loudness_in_runs: loudness,
        offline_levels: offline,
        pairs: pairs.map((x) => x.ms),
        misfit,
        machine_spacing_ms: spacing,
        pairs_less_spacing: rel,
        misfit_less_spacing: misfitRel,
        pair_figures: pairFigures,
        starts_machine,
        buzz_after_motor_ms: afterMotor,
        heard_vs_motor_ms: heardVsMotor,
        set_ahead_ms: setAhead,
        latency_ms: latency,
        gaps_ms: gaps,
        lead_ms: lead,
        fill_at_said_ms: fill,
        buzz_onsets: buzz.map(Math.round),
        motor_onsets: motor.map(Math.round),
        melody_onsets: tap.melody.map(([t]) => Math.round(t)).slice(-12),
        heard: tap.heard.length,
        errors,
      };
    } finally {
      await b.close();
    }
  }

  /** `vibra-heard` (--die: the 6610i 04.40, whose start plays its tune with two vibra runs), the phone's own DSP code,
   *  its sound queued 1.5 s (the browser's default), in three phases (`phase`): as the host leaves it; rested before
   *  the tune (the sound leading the machine's word by the queue); and with the queue off, where only what a person
   *  hears is held (the buzz after the motor, the heard moment, no dropout) and the pairs and set start are printed as
   *  a measurement (`MEASURED`). `latencyHint` labels a run `STAND_IN`; `probe` false runs the queue-off phase as the
   *  page is (`CONTROL`).
   *
   *  In the queued phases each buzz onset lands with its melody segment as the machine spaced them (paired by rhythm,
   *  each pair less `machineSpacing` within `PAIR_MIN_MS`..`PAIR_MAX_MS`, the rest's misfit at most `MISFIT_MS` over
   *  two pairs or more); each comes 0..`AFTER_MOTOR_MS` after the sink's motor onset; the page's heard moment
   *  (`onVibraHeard`) is within `HEARD_MS` of it; the buzz's set is started by it; no dropout over `GAP_MS`. The rested
   *  phase's sound leads by `FULL_LEAD_MS` or more. The core's pacing at and around each start is recorded, telling a
   *  late sink from a late machine. The buzz plays at `buzzLevel` (else the default), its onsets measured against that
   *  level (`BUZZ_THRESHOLD`). Every check holds over two onsets or runs at least and says why when it fails. */
  async function test_vibra_heard() {
    const left = await phase("left");
    const rested = await phase("rested");
    const off = await phase("off");
    return {
      ok: left.ok && rested.ok && off.ok,
      queue: String(QUEUE_MS),
      buzz_level: buzzLevel ?? "default",
      ...(latencyHint === null ? {} : { latency_hint_s: latencyHint, stand_in: STAND_IN }),
      ...(probeOn ? {} : { run: CONTROL }),
      phases: [left, rested, off],
    };
  }
  return { test_vibra_heard };
}
