// SPDX-License-Identifier: MPL-2.0
// The vibra's buzz: a small vibration motor heard through a phone's body held in a hand, synthesised in the page's
// audio graph while the running phone's vibra runs. It is quiet, well under the ringtone, and plays in the phone's
// audio context through the phone's own output, so the browser's volume, the page going to the background and a kept
// sound's ducking apply to it as to the phone's sound.
//
// The model, an eccentric mass on a small brushed motor as phones of the 2000s had:
// - **Speed** (`speed`, 0 to 1 of the full turn) follows the vibra as a first-order lag up and down: it spins up over
//   tens of milliseconds, rising in pitch, and coasts down as it stops. Such motors take 26–58 ms to their first felt
//   vibration, 28–100 ms to half their amplitude and 45–130 ms to stop [W: Precision Microdrives' data sheets 303-102,
//   307-103, 310-118 and 324-104, their "typical haptic characteristics", read 2026-11-11]; as lags, about 32 ms up and
//   45 ms down for a pager-sized motor [D: half the amplitude is 0.71 of the speed, as its force goes with the speed
//   squared: 1.2 time constants].
// - **Turn**: one oscillator at the full turn (`hz`) times the speed, so its phase never jumps, with a slow drift (two
//   slow sines at unrelated rates) [S]. The motor turns at about 9,000–14,000 rpm, 150–230 Hz [W: Precision
//   Microdrives' 6 mm pager motor, rated 9,000 rpm, and cylinder motors' data sheets of 2009 at 12,000 ± 2,500 rpm at 3
//   V, read 2026-11-11]; 158 Hz here [S]. Its wave: the turn, a strong 2nd and 3rd (what a phone's speaker, rolling off
//   under about 300 Hz, still plays), a little 4th and 5th, and the 6th of a three-slot rotor's commutation [S].
// - **Pull** grows with the speed squared (an unbalanced mass's force), so pitch and level rise together and start and
//   end at nothing [D].
// - **Body**: a direct path and a few modes under a gentle low-pass, the first near the turn, about 220 Hz [W: an
//   assembled phone's first natural frequency measured at 220.3 Hz, a 2005 FFT study, read 2026-11-11], two of the case
//   and board higher [S]; a hand damps them (low Q).
// - **Brushes**: band-passed noise, seeded (the same each time), its level with the speed [S].
//
// No surface contact: the phone is in a hand. The whole is trimmed to the level of the buzz before this model [C:run:
// an offline render, its RMS while on 0.0176 for both]. An envelope guards its edges (open while it runs, closing once
// the coast is all but done) and is the level the tests read. Last comes the person's level (`LEVEL`, decibels: 0 is
// the model's own, the default 10 dB under it), reached by a short lag, never a click.
//
// The graph is made at the first run in a context and kept; a new context gets its own. Between runs only its static
// part stays (filters, gains, envelope, the brushes' noise, the turn's wave). Its sources (speed, turn, the drift's
// sines, brushes) are made at a run's start after rest and stopped once the envelope has closed after the vibra stops
// (`rest`), so at rest the audio thread computes nothing of it. An on during the coast keeps them: the motor spins up
// from where it is. Each set of sources starts from the same phase.

import type { MotorModel } from "@ngfxe/core";

import { seeded } from "../shared/lib/random";

/** The buzz's sound. */
export const BUZZ = {
  /** The motor's full turn, hertz. */
  hz: 158,
  /** Its speed's lags, seconds: up to full speed, and down as it coasts to a stop. */
  tauUp: 0.032,
  tauDown: 0.045,
  /** The speed's drift: its slower sine's rate, hertz, and how far it goes either way, a share of the speed. */
  driftHz: 0.5,
  drift: 0.015,
  /** The turn's wave: each harmonic's amplitude, the turn first. */
  harmonics: [1, 0.6, 0.4, 0.15, 0.05, 0.08],
  /** The body: its direct path's gain, its modes (hertz, Q, gain), and the low-pass over them, hertz. */
  direct: 0.5,
  body: [
    { hz: 220, q: 1.2, gain: 0.4 },
    { hz: 650, q: 1.5, gain: 1.0 },
    { hz: 1600, q: 2, gain: 0.7 },
  ],
  lowpassHz: 3500,
  /** The brushes: their noise's band (hertz, Q) and its level at full speed. */
  brushHz: 5000,
  brushQ: 1.2,
  brush: 0.6,
  /** The whole's trim: its level while it runs as the buzz's before this model. */
  trim: 0.688,
  /** The envelope's level while it runs. */
  peak: 0.05,
  /** Its opening's time constant, seconds (95 % open in three); at the end, how long it stays open through the coast
   *  and its close after, seconds. */
  opening: 0.004,
  hold: 0.05,
  fadeOut: 0.03,
  /** How long its sources run past the envelope's close before they stop, seconds: the last of the coast. */
  rest: 0.1,
} as const;

/** When a run's sources stop after the vibra does, seconds after it (none starting since): the envelope's close and
 *  the margin. */
export const RESTS_AFTER = BUZZ.hold + BUZZ.fadeOut + BUZZ.rest;

/** The person's buzz level on top of the model's own (`BUZZ`, 0 dB): decibels from `min` to `max` in `step`s,
 *  `fallback` where none is kept. A change reaches a running buzz as a lag of time constant `lag` seconds (all but
 *  settled in three), so it never clicks and nothing restarts. Decibels, because an equal slider step is then an equal
 *  step of loudness. */
export const LEVEL = {
  min: -30,
  max: 0,
  step: 1,
  fallback: -10,
  lag: 0.015,
} as const;

/** A level in decibels as a gain. */
export function gainOf(db: number): number {
  return 10 ** (db / 20);
}

/** The motor as the sound's sink follows it while the phone's sound is heard (`@ngfxe/core`'s `src/motor.ts`): its
 *  speed's lags and the envelope's, as `speedTo` and `envelopeTo` have them here. */
export const MOTOR: MotorModel = {
  tauUp: BUZZ.tauUp,
  tauDown: BUZZ.tauDown,
  opening: BUZZ.opening,
  hold: BUZZ.hold,
  fadeOut: BUZZ.fadeOut,
  peak: BUZZ.peak,
};

/** The envelope's gain at `now` (seconds of its context) set to the level on, or held through the coast and closed:
 *  from `from` (its value now), never a jump, so never a click. */
export function envelopeTo(gain: AudioParam, now: number, on: boolean, from = gain.value): void {
  gain.cancelScheduledValues(now);
  gain.setValueAtTime(from, now);
  if (on) {
    gain.setTargetAtTime(BUZZ.peak, now, BUZZ.opening);
  } else {
    gain.linearRampToValueAtTime(from, now + BUZZ.hold);
    gain.linearRampToValueAtTime(0, now + BUZZ.hold + BUZZ.fadeOut);
  }
}

/** The motor's speed at `now` set to spin up (`on`) or coast down: a lag from wherever it is. */
export function speedTo(speed: AudioParam, now: number, on: boolean): void {
  speed.cancelScheduledValues(now);
  speed.setTargetAtTime(on ? 1 : 0, now, on ? BUZZ.tauUp : BUZZ.tauDown);
}

/** The page's sound's sink as the buzz takes its motor: its node and the output that carries the motor's speed
 *  (channel 0) and the envelope (channel 1), as the sound is heard (`@ngfxe/core`'s `MOTOR_OUTPUT`). */
export interface BuzzControl {
  node: AudioNode;
  output: number;
}

/** The buzz's nodes in a context: its envelope's gain, its sources (a set started where none runs, `wake`, and stopped
 *  at rest, `rest`) and how to end them all. A set made while the page's sound has a sink follows the sink's motor
 *  (`controlled`): its speed and envelope are the sink's, as the sound is heard; else they are its own (`speed`,
 *  `envelope`), set by `Buzz`. */
export interface BuzzGraph {
  envelope: AudioParam;
  /** The person's level, after the envelope (1: the model's own). */
  level: AudioParam;
  /** A set made and started at `when` where none runs: its speed to set, or null where the sink's motor drives it. */
  wake(when: number): AudioParam | null;
  /** The running set's own speed; null at rest, or where the sink's motor drives it. */
  speed(): AudioParam | null;
  /** Whether the running set follows the sink's motor. */
  controlled(): boolean;
  /** The running set stopped at `when` (now where none is given: let go at once) — none running after. */
  rest(when?: number): void;
  /** How many of its sources run now: 0 at rest. */
  sources(): number;
  stop(): void;
}

/** The buzz's graph in `context`, to `destination` (the context's own): its static part, silent, with no source until a
 *  run wakes a set. Each set follows the sink `control` gives when it wakes (none: its own speed and envelope). */
export function buzzGraph(
  context: BaseAudioContext,
  destination: AudioNode = context.destination,
  control: () => BuzzControl | null = () => null,
): BuzzGraph {
  const gain = (g: number) => {
    const n = context.createGain();
    n.gain.value = g;
    return n;
  };
  const filter = (type: BiquadFilterType, hz: number, q: number) => {
    const f = context.createBiquadFilter();
    f.type = type;
    f.frequency.value = hz;
    f.Q.value = q;
    return f;
  };
  const env = gain(0);
  const trim = gain(BUZZ.trim);
  // the person's level last, after the envelope: the model's own sound (1) unless `Buzz.setLevel` says otherwise
  const person = gain(1);
  trim.connect(env).connect(person).connect(destination);
  // the turn's wave
  const real = new Float32Array(BUZZ.harmonics.length + 1);
  const imag = new Float32Array(BUZZ.harmonics.length + 1);
  BUZZ.harmonics.forEach((a, i) => {
    imag[i + 1] = a;
  });
  const wave = context.createPeriodicWave(real, imag);
  // the pull: the turn times the speed squared
  const pull = gain(0);
  const squared = context.createWaveShaper();
  const curve = new Float32Array(4097);
  for (let i = 0; i < curve.length; i++) curve[i] = ((i / (curve.length - 1)) * 2 - 1) ** 2;
  squared.curve = curve;
  squared.connect(pull.gain);
  // the body: its direct path and its modes, under a gentle low-pass
  const low = filter("lowpass", BUZZ.lowpassHz, 0.7);
  pull.connect(gain(BUZZ.direct)).connect(low);
  for (const m of BUZZ.body)
    pull
      .connect(filter("bandpass", m.hz, m.q))
      .connect(gain(m.gain))
      .connect(low);
  low.connect(trim);
  // the brushes: generated noise (looped by each set's source), its level with the speed
  const noise = context.createBuffer(1, Math.round(2 * context.sampleRate), context.sampleRate);
  const n = noise.getChannelData(0);
  const next = seeded(23);
  for (let i = 0; i < n.length; i++) n[i] = next() * 2 - 1;
  const level = gain(BUZZ.brush);
  const brush = gain(0);
  level.connect(brush.gain);
  const band = filter("bandpass", BUZZ.brushHz, BUZZ.brushQ);
  band.connect(brush).connect(trim);
  // a run's sources, the nodes made for them alone, and the sink it follows (none: its own speed)
  let run: {
    speed: ConstantSourceNode | null;
    sources: AudioScheduledSourceNode[];
    own: AudioNode[];
    /** The sink it follows, and the splitter it takes the motor through. */
    control: { node: AudioNode; split: AudioNode } | null;
  } | null = null;
  const wake = (when: number): AudioParam | null => {
    if (run) return run.speed?.offset ?? null;
    // the speed, 0 to 1: the sink's motor (its speed, and its envelope on the envelope's gain, from nothing), or a
    // source of its own
    const ctl = control();
    let motor: AudioNode;
    let speed: ConstantSourceNode | null = null;
    let follows: { node: AudioNode; split: AudioNode } | null = null;
    if (ctl) {
      const split = context.createChannelSplitter(2);
      ctl.node.connect(split, ctl.output);
      env.gain.cancelScheduledValues(when);
      env.gain.setValueAtTime(0, when);
      split.connect(env.gain, 1);
      follows = { node: ctl.node, split };
      motor = split;
    } else {
      speed = context.createConstantSource();
      speed.offset.value = 0;
      motor = speed;
    }
    // the turn: its frequency the full turn times the speed, plus the drift
    const rotor = context.createOscillator();
    rotor.frequency.value = 0;
    rotor.setPeriodicWave(wave);
    const turn = gain(BUZZ.hz);
    motor.connect(turn, 0).connect(rotor.frequency);
    const drift = gain(BUZZ.hz * BUZZ.drift);
    const shares: GainNode[] = [];
    const slow = (
      [
        [BUZZ.driftHz, 0.6],
        [BUZZ.driftHz * 2.37, 0.4],
      ] as const
    ).map(([hz, share]) => {
      const o = context.createOscillator();
      o.frequency.value = hz;
      const g = gain(share);
      shares.push(g);
      o.connect(g).connect(drift);
      return o;
    });
    drift.connect(rotor.frequency);
    motor.connect(squared, 0);
    motor.connect(level, 0);
    rotor.connect(pull);
    const brushes = context.createBufferSource();
    brushes.buffer = noise;
    brushes.loop = true;
    brushes.connect(band);
    const sources: AudioScheduledSourceNode[] = [...(speed ? [speed] : []), rotor, ...slow, brushes];
    for (const s of sources) s.start(when);
    run = { speed, sources, own: [turn, drift, ...shares], control: follows };
    return speed?.offset ?? null;
  };
  const rest = (when?: number): void => {
    const r = run;
    if (!r) return;
    run = null;
    for (const s of r.sources) {
      try {
        s.stop(when);
      } catch {
        // already stopped
      }
    }
    // stopped now: let go at once (a stop ahead, offline, plays to its time), the sink's motor no longer taken
    if (when === undefined) {
      for (const x of [...r.sources, ...r.own]) x.disconnect();
      if (r.control) {
        r.control.node.disconnect(r.control.split);
        r.control.split.disconnect();
      }
    }
  };
  return {
    envelope: env.gain,
    level: person.gain,
    wake,
    speed: () => run?.speed?.offset ?? null,
    controlled: () => run?.control != null,
    rest,
    sources: () => run?.sources.length ?? 0,
    stop() {
      rest();
      env.disconnect();
      person.disconnect();
    },
  };
}

/** The timers a `Buzz` runs its rest on (the page's own, or a test's). */
export interface BuzzTimers {
  after(ms: number, f: () => void): number;
  cancel(id: number): void;
}

/** The page's timers. */
const PAGE_TIMERS: BuzzTimers = {
  after: (ms, f) => window.setTimeout(f, ms),
  cancel: (id) => {
    window.clearTimeout(id);
  },
};

/** The buzz following the phone's vibra in the audio context `context` gives (null: none, nothing plays). It runs while
 *  the machine's vibra runs (`set`, from the status), while the sink's motor runs as the sound is heard (`heard`), or
 *  while an on is on the sound's way to it (`ahead`): a set is woken at the first of them after rest and let go once
 *  all have stopped. A set made while the page's sound has a sink is the sink's motor's: woken ahead of its sound,
 *  silent until the sink's motor runs (`BuzzGraph.controlled`), and never let go while an on is on the way; its onset
 *  comes from the sink, sample by sample, not from when it woke. A set of its own spins up and opens as it starts, and
 *  coasts and closes as it stops. */
export class Buzz {
  readonly #context: () => BaseAudioContext | null;
  readonly #make: (c: BaseAudioContext) => BuzzGraph;
  readonly #timers: BuzzTimers;
  #graph: { context: BaseAudioContext; nodes: BuzzGraph } | null = null;
  /** The machine's vibra, the sink's motor as heard, an on on the sound's way, and whether any of them runs (as last
   *  followed). */
  #on = false;
  #heard = false;
  #ahead = false;
  #going = false;
  /** The rest waiting after a stop: an on cancels it. */
  #resting: number | null = null;
  /** The person's level, a gain (`LEVEL`'s fallback until one is set). */
  #level = gainOf(LEVEL.fallback);

  constructor(
    context: () => BaseAudioContext | null,
    make: (c: BaseAudioContext) => BuzzGraph = buzzGraph,
    timers: BuzzTimers = PAGE_TIMERS,
  ) {
    this.#context = context;
    this.#make = make;
    this.#timers = timers;
  }

  /** The machine's vibra started or stopped (the status's). */
  set(on: boolean): void {
    if (on === this.#on) return;
    this.#on = on;
    this.#follow();
  }

  /** The sink's motor as the sound is heard (`@ngfxe/core`'s `onVibraHeard`), on or off; null: the sound no longer
   *  carries it, as off. */
  heard(on: boolean | null): void {
    const h = on === true;
    if (h === this.#heard) return;
    this.#heard = h;
    this.#follow();
  }

  /** An on on the sound's way to the sink's motor (`@ngfxe/core`'s `onVibraAhead`: said, not heard yet), or none. A set
   *  is woken while one is, silent until the sink's motor runs, so the motor never starts with no set to drive, however
   *  late the output hears it. */
  ahead(on: boolean): void {
    if (on === this.#ahead) return;
    this.#ahead = on;
    this.#follow();
  }

  /** The person's level, decibels (`LEVEL`): new graphs start at it, and the current one goes to it as a lag
   *  (`LEVEL.lag`), even while buzzing: no click, its set and envelope untouched. */
  setLevel(db: number): void {
    this.#level = gainOf(db);
    const g = this.#graph;
    if (!g || g.context.state === "closed") return;
    const now = g.context.currentTime;
    const p = g.nodes.level;
    p.cancelScheduledValues(now);
    p.setValueAtTime(p.value, now);
    p.setTargetAtTime(this.#level, now, LEVEL.lag);
  }

  // Any running: a set woken where none runs, at the context's time now; a set of its own spins up and opens, or coasts
  // and closes (one the sink drives follows the sink alone). None running: the sources are let go once the envelope has
  // closed, unless one starts again first.
  #follow(): void {
    const on = this.#on || this.#heard || this.#ahead;
    if (on === this.#going) return;
    this.#going = on;
    const context = this.#context();
    if (!context || context.state === "closed") return;
    if (this.#graph?.context !== context) {
      // off with no graph yet: nothing to stop
      if (!on) return;
      this.#cancelRest();
      this.#graph?.nodes.stop();
      this.#graph = { context, nodes: this.#make(context) };
      // a new graph at the person's level from its start (silent until a set wakes: nothing to ramp)
      this.#graph.nodes.level.value = this.#level;
    }
    const g = this.#graph.nodes;
    const now = context.currentTime;
    this.#cancelRest();
    if (on) g.wake(now);
    if (!g.controlled()) {
      const speed = g.speed();
      if (speed) speedTo(speed, now, on);
      envelopeTo(g.envelope, now, on);
    }
    if (!on) {
      this.#resting = this.#timers.after(RESTS_AFTER * 1000, () => {
        this.#resting = null;
        if (!this.#going) this.#graph?.nodes.rest();
      });
    }
  }

  #cancelRest(): void {
    if (this.#resting === null) return;
    this.#timers.cancel(this.#resting);
    this.#resting = null;
  }

  /** Whether it runs, its envelope's level now (its own: 0 where the sink drives it), and how many of its sources run
   *  (0 at rest). */
  facts(): { on: boolean; gain: number; sources: number } {
    const g = this.#graph?.nodes;
    return { on: this.#going, gain: g ? g.envelope.value : 0, sources: g ? g.sources() : 0 };
  }

  dispose(): void {
    this.#on = false;
    this.#heard = false;
    this.#ahead = false;
    this.#going = false;
    this.#cancelRest();
    this.#graph?.nodes.stop();
    this.#graph = null;
  }
}

/** Schedules the vibra's runs on `g` at `edges` (seconds, on and off alternately from the first) as `Buzz.set` does
 *  live: a set woken at each on after rest and kept through an on in the coast, stopped where the next on comes after
 *  it has rested; the envelope from silence at an on, from its level at an off. */
export function scheduleRuns(g: BuzzGraph, edges: readonly number[]): void {
  edges.forEach((t, i) => {
    const on = i % 2 === 0;
    if (on) {
      const speed = g.wake(t);
      if (speed) speedTo(speed, t, true);
    } else {
      const speed = g.speed();
      if (speed) speedTo(speed, t, false);
      const next = edges[i + 1];
      if (next === undefined || next > t + RESTS_AFTER) g.rest(t + RESTS_AFTER);
    }
    envelopeTo(g.envelope, t, on, on ? 0 : BUZZ.peak);
  });
}

/** The buzz alone, rendered offline: `seconds` of it at `rate`, the vibra switched at `edges` (seconds, on and off
 *  alternately from the first), at level `db` (decibels; 0 is the model's own), as 16-bit mono PCM (the test drivers'
 *  recording). */
export async function renderBuzz(
  seconds: number,
  edges: readonly number[],
  rate = 48_000,
  db = 0,
): Promise<Int16Array> {
  const context = new OfflineAudioContext(1, Math.round(seconds * rate), rate);
  const g = buzzGraph(context);
  g.level.value = gainOf(db);
  scheduleRuns(g, edges);
  const out = (await context.startRendering()).getChannelData(0);
  return Int16Array.from(out, (v) => Math.round(Math.max(-1, Math.min(1, v)) * 32767));
}
