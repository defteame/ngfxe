// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import {
  Buzz,
  BUZZ,
  buzzGraph,
  envelopeTo,
  gainOf,
  LEVEL,
  RESTS_AFTER,
  scheduleRuns,
  speedTo,
  type BuzzGraph,
  type BuzzTimers,
} from "./buzz";

type Event =
  | { kind: "set"; value: number; at: number }
  | { kind: "ramp"; value: number; at: number }
  | { kind: "target"; value: number; at: number; tau: number };

/** An AudioParam that keeps its automation: each call, and its value at a time (a ramp's straight line, a target's
 *  curve from the value it found). */
function testParam() {
  const events: Event[] = [];
  const calls: string[] = [];
  const valueAt = (t: number): number => {
    // what the events before `t` leave: a value held from a time, or a target's curve from the value it found
    let s = { v: 0, at: 0, goal: 0, tau: 0, curve: false };
    const value = (x: number) => (s.curve ? s.goal + (s.v - s.goal) * Math.exp(-(x - s.at) / s.tau) : s.v);
    for (const e of events) {
      if (e.kind === "ramp") {
        // a straight line from where the event before it left the value to its own, at its own time
        if (t < e.at) return t <= s.at ? value(t) : s.v + ((e.value - s.v) * (t - s.at)) / (e.at - s.at);
        s = { v: e.value, at: e.at, goal: 0, tau: 0, curve: false };
      } else {
        if (t < e.at) return value(t);
        s =
          e.kind === "set"
            ? { v: e.value, at: e.at, goal: 0, tau: 0, curve: false }
            : { v: value(e.at), at: e.at, goal: e.value, tau: e.tau, curve: true };
      }
    }
    return value(t);
  };
  let now = 0;
  const param = {
    get value() {
      return valueAt(now);
    },
    // a value put straight on the param (a graph's start): held from now
    set value(v: number) {
      calls.push(`value ${v}`);
      events.push({ kind: "set", value: v, at: now });
    },
    cancelScheduledValues(t: number) {
      calls.push(`cancel ${t}`);
      for (let i = events.length - 1; i >= 0; i--) if ((events[i]?.at ?? 0) >= t) events.splice(i, 1);
    },
    setValueAtTime(v: number, t: number) {
      calls.push(`set ${v} at ${t}`);
      events.push({ kind: "set", value: v, at: t });
    },
    linearRampToValueAtTime(v: number, t: number) {
      calls.push(`ramp ${v} by ${t}`);
      events.push({ kind: "ramp", value: v, at: t });
    },
    setTargetAtTime(v: number, t: number, tau: number) {
      calls.push(`target ${v} at ${t} over ${tau}`);
      events.push({ kind: "target", value: v, at: t, tau });
    },
  };
  return {
    param: param as unknown as AudioParam,
    calls,
    valueAt,
    at(t: number) {
      now = t;
    },
  };
}

/** Timers the test runs by hand: those waiting, fired at once by `fire`. */
function testTimers() {
  let last = 0;
  const waiting = new Map<number, () => void>();
  const timers: BuzzTimers = {
    after: (_ms, f) => {
      waiting.set(++last, f);
      return last;
    },
    cancel: (id) => {
      waiting.delete(id);
    },
  };
  return {
    timers,
    waiting,
    fire() {
      const due = [...waiting.values()];
      waiting.clear();
      for (const f of due) f();
    },
  };
}

/** A context whose clock the test sets, its graphs made by a stand-in that keeps their envelope, speed and level. */
function testContext() {
  const env = testParam();
  const speed = testParam();
  const level = testParam();
  const ctx = { currentTime: 0, state: "running" as AudioContextState };
  const graphs: { stopped: boolean }[] = [];
  const make = (): BuzzGraph => {
    const g = { stopped: false };
    graphs.push(g);
    return {
      envelope: env.param,
      level: level.param,
      wake: () => speed.param,
      speed: () => speed.param,
      controlled: () => false,
      rest: () => undefined,
      sources: () => 0,
      stop() {
        g.stopped = true;
      },
    };
  };
  return {
    ctx,
    env,
    speed,
    level,
    graphs,
    make,
    time(t: number) {
      ctx.currentTime = t;
      env.at(t);
      speed.at(t);
      level.at(t);
    },
  };
}

/** When the envelope has closed after the vibra stops, seconds. */
const CLOSED = BUZZ.hold + BUZZ.fadeOut;

describe("the vibra's buzz", () => {
  it("spins the motor up over tens of milliseconds and lets it coast down, from wherever it is", () => {
    const s = testParam();
    speedTo(s.param, 1, true);
    expect(s.calls).toEqual(["cancel 1", `target 1 at 1 over ${BUZZ.tauUp}`]);
    // still at rest at the edge, a lag's 63 % one time constant on, all but full speed by 0.2 s
    expect(s.valueAt(1)).toBe(0);
    expect(s.valueAt(1 + BUZZ.tauUp)).toBeCloseTo(1 - Math.exp(-1), 6);
    expect(s.valueAt(1.2)).toBeGreaterThan(0.99);
    // stopped: it coasts from where it was, 37 % one time constant on
    speedTo(s.param, 2, false);
    expect(s.calls.slice(2)).toEqual(["cancel 2", `target 0 at 2 over ${BUZZ.tauDown}`]);
    const at = s.valueAt(2);
    expect(s.valueAt(2 + BUZZ.tauDown)).toBeCloseTo(at * Math.exp(-1), 6);
    // never a jump: just before and just after each edge alike
    for (const t of [1, 2]) expect(Math.abs(s.valueAt(t + 1e-6) - s.valueAt(t - 1e-6))).toBeLessThan(1e-3);
    // a motor's: tens of milliseconds each way, its coast no quicker than its start
    expect(BUZZ.tauUp).toBeGreaterThanOrEqual(0.02);
    expect(BUZZ.tauUp).toBeLessThanOrEqual(0.06);
    expect(BUZZ.tauDown).toBeGreaterThanOrEqual(BUZZ.tauUp);
    expect(BUZZ.tauDown).toBeLessThanOrEqual(0.08);
  });

  it("opens its envelope at the start, holds it through the coast and closes it, never a jump", () => {
    const p = testParam();
    envelopeTo(p.param, 1, true);
    expect(p.calls).toEqual(["cancel 1", "set 0 at 1", `target ${BUZZ.peak} at 1 over ${BUZZ.opening}`]);
    p.at(2);
    envelopeTo(p.param, 2, false);
    expect(p.calls.slice(3)).toEqual([
      "cancel 2",
      `set ${BUZZ.peak} at 2`,
      `ramp ${BUZZ.peak} by ${2 + BUZZ.hold}`,
      `ramp 0 by ${2 + BUZZ.hold + BUZZ.fadeOut}`,
    ]);
    // its level: none before, a curve up from nothing, the level held, held through the coast, a ramp down, none
    // after
    expect(p.valueAt(0.5)).toBe(0);
    expect(p.valueAt(1)).toBe(0);
    expect(p.valueAt(1 + BUZZ.opening * Math.LN2)).toBeCloseTo(BUZZ.peak / 2, 6);
    expect(p.valueAt(1.5)).toBeCloseTo(BUZZ.peak, 9);
    expect(p.valueAt(2 + BUZZ.hold / 2)).toBeCloseTo(BUZZ.peak, 6);
    expect(p.valueAt(2 + BUZZ.hold + BUZZ.fadeOut / 2)).toBeCloseTo(BUZZ.peak / 2, 6);
    expect(p.valueAt(3)).toBe(0);
    // quiet: well under a full-scale sound
    expect(BUZZ.peak).toBeLessThanOrEqual(0.1);
    // open in a few milliseconds, as the motor starts from rest: its sound is nothing at the edge itself
    expect(BUZZ.opening).toBeGreaterThanOrEqual(0.002);
    expect(BUZZ.opening).toBeLessThanOrEqual(0.01);
    // closed while the motor's pull is all but gone (it goes with the speed squared), and soon enough that a pause
    // read every 50 ms finds it shut by its third reading
    expect(Math.exp((-2 * CLOSED) / BUZZ.tauDown)).toBeLessThan(0.03);
    expect(CLOSED).toBeLessThanOrEqual(0.09);
  });

  it("follows the vibra in the running phone's context, its graph made once and kept", () => {
    const t = testContext();
    const b = new Buzz(() => t.ctx as unknown as BaseAudioContext, t.make, testTimers().timers);
    t.time(1);
    b.set(true);
    expect(t.graphs).toHaveLength(1);
    expect(t.speed.calls).toEqual(["cancel 1", `target 1 at 1 over ${BUZZ.tauUp}`]);
    t.time(1.5);
    expect(b.facts().on).toBe(true);
    expect(b.facts().gain).toBeCloseTo(BUZZ.peak, 9);
    expect(t.speed.valueAt(1.5)).toBeGreaterThan(0.99);
    b.set(false);
    t.time(1.5 + CLOSED);
    expect(b.facts()).toEqual({ on: false, gain: 0, sources: 0 });
    expect(t.speed.valueAt(1.5 + CLOSED)).toBeLessThan(0.2);
    // the next run in the same graph, its motor spun up again from where the coast left it
    t.time(3);
    b.set(true);
    t.time(3 + BUZZ.opening * Math.LN2);
    expect(b.facts().gain).toBeCloseTo(BUZZ.peak / 2, 6);
    // stopped short in its opening: held where it is through the coast, then closed
    b.set(false);
    const at = 3 + BUZZ.opening * Math.LN2;
    expect(t.env.calls.slice(-3)).toEqual([
      `set ${t.env.valueAt(at)} at ${at}`,
      `ramp ${t.env.valueAt(at)} by ${at + BUZZ.hold}`,
      `ramp 0 by ${at + BUZZ.hold + BUZZ.fadeOut}`,
    ]);
    expect(t.graphs).toHaveLength(1);
    b.dispose();
    expect(t.graphs[0]?.stopped).toBe(true);
  });

  it("plays nothing without a context, and moves to a new one", () => {
    let ctx: ReturnType<typeof testContext> | null = null;
    const made = testContext();
    const b = new Buzz(() => (ctx ? (ctx.ctx as unknown as BaseAudioContext) : null), made.make, testTimers().timers);
    b.set(true);
    b.set(false);
    expect(made.graphs).toHaveLength(0);
    ctx = testContext();
    b.set(true);
    expect(made.graphs).toHaveLength(1);
    b.set(false);
    // the page made its context again (it came back from the background): a graph there, the old one ended
    ctx = testContext();
    b.set(true);
    expect(made.graphs).toHaveLength(2);
    expect(made.graphs[0]?.stopped).toBe(true);
    b.dispose();
  });
});

describe("the buzz's level", () => {
  it("is decibels from −30 to 0 (the model's own sound), 1 dB a step, quieter than the model where none is kept", () => {
    expect([LEVEL.min, LEVEL.max, LEVEL.step]).toEqual([-30, 0, 1]);
    expect(LEVEL.fallback).toBeLessThan(LEVEL.max);
    expect(LEVEL.fallback).toBeGreaterThanOrEqual(LEVEL.min);
    expect(gainOf(0)).toBe(1);
    expect(gainOf(-20)).toBeCloseTo(0.1, 9);
    expect(gainOf(-10)).toBeCloseTo(0.3162, 4);
  });

  it("starts a graph made later at the level set, and puts the model's own sound in an offline render", () => {
    const t = testContext();
    const b = new Buzz(() => t.ctx as unknown as BaseAudioContext, t.make, testTimers().timers);
    // set before any graph: nothing to move yet
    b.setLevel(-20);
    expect(t.level.calls).toEqual([]);
    t.time(1);
    b.set(true);
    expect(t.level.calls).toEqual([`value ${gainOf(-20)}`]);
    expect(t.level.valueAt(1)).toBeCloseTo(0.1, 9);
    b.dispose();
    // the model's graph alone (a render's, the haptics row's): the level at the model's own
    const a = standInAudio();
    expect(buzzGraph(a.ctx as unknown as BaseAudioContext).level.value).toBe(1);
  });

  it("moves a running buzz to a new level as a short lag from where it stands: no click, its set and envelope as they were", () => {
    const t = testContext();
    const timers = testTimers();
    const b = new Buzz(() => t.ctx as unknown as BaseAudioContext, t.make, timers.timers);
    b.setLevel(LEVEL.fallback);
    t.time(1);
    b.set(true);
    t.time(1.5);
    const env = [...t.env.calls];
    const speed = [...t.speed.calls];
    b.setLevel(0);
    expect(t.level.calls.slice(1)).toEqual([
      "cancel 1.5",
      `set ${gainOf(LEVEL.fallback)} at 1.5`,
      `target 1 at 1.5 over ${LEVEL.lag}`,
    ]);
    // never a jump, and there in a few lags: a slider's move is heard at once and smoothly
    expect(Math.abs(t.level.valueAt(1.5 + 1e-6) - t.level.valueAt(1.5 - 1e-6))).toBeLessThan(1e-3);
    expect(t.level.valueAt(1.5 + 5 * LEVEL.lag)).toBeGreaterThan(0.99);
    expect(LEVEL.lag).toBeLessThanOrEqual(0.03);
    // nothing else touched: no set woken or let go, the envelope and the speed as they were, still running
    expect(t.env.calls).toEqual(env);
    expect(t.speed.calls).toEqual(speed);
    expect(t.graphs).toHaveLength(1);
    expect(timers.waiting.size).toBe(0);
    expect(b.facts().on).toBe(true);
    // a second move mid-lag: from where the first left it
    t.time(1.505);
    const mid = t.level.valueAt(1.505);
    b.setLevel(-30);
    expect(t.level.calls.slice(-3)).toEqual([
      "cancel 1.505",
      `set ${mid} at 1.505`,
      `target ${gainOf(-30)} at 1.505 over ${LEVEL.lag}`,
    ]);
    b.dispose();
  });
});

/** A source a stand-in context made: what it is, when it was started and stopped, whether it was let go. */
interface Made {
  kind: string;
  started: number | null;
  stopped: number | null;
  disconnected: boolean;
}

/** A context of stand-in nodes (no Web Audio under the tests), the real graph made in it: the sources it makes, each
 *  started, stopped (once at most) and let go. */
function standInAudio() {
  const made: Made[] = [];
  /** The automation asked of any param: its own speed's and envelope's runs (a target, a ramp). */
  let automated = 0;
  const param = () => ({
    value: 0,
    setTargetAtTime: () => {
      automated++;
    },
    cancelScheduledValues: () => undefined,
    setValueAtTime: () => undefined,
    linearRampToValueAtTime: () => {
      automated++;
    },
  });
  const node = () => ({
    connect: (to: unknown) => to,
    disconnect: () => undefined,
    gain: param(),
    frequency: param(),
    Q: param(),
    offset: param(),
    type: "",
    curve: null as Float32Array | null,
  });
  const ctx = {
    currentTime: 0,
    sampleRate: 8000,
    state: "running" as AudioContextState,
    destination: node(),
    createGain: node,
    createBiquadFilter: node,
    createWaveShaper: node,
    createPeriodicWave: () => ({}),
    createBuffer: (_channels: number, length: number) => ({ getChannelData: () => new Float32Array(length) }),
    createConstantSource: () => source("speed"),
    createChannelSplitter: () => {
      const split = { ...node(), kind: "splitter", disconnected: false };
      split.disconnect = () => {
        split.disconnected = true;
      };
      return split;
    },
    createOscillator: () => source("oscillator"),
    createBufferSource: () => source("brushes"),
  };
  function source(kind: string) {
    const m: Made = { kind, started: null, stopped: null, disconnected: false };
    made.push(m);
    return {
      ...node(),
      buffer: null as unknown,
      loop: false,
      setPeriodicWave: () => undefined,
      start: (when = 0) => {
        m.started = when;
      },
      stop: (when: number = ctx.currentTime) => {
        if (m.stopped !== null) throw new Error("stopped twice");
        m.stopped = when;
      },
      disconnect: () => {
        m.disconnected = true;
      },
    };
  }
  return {
    ctx,
    made,
    running: () => made.filter((m) => m.started !== null && m.stopped === null).length,
    automated: () => automated,
  };
}

/** The page's sound's sink as the buzz takes its motor: what is connected to it from its outputs, and let go. */
function standInSink() {
  const to: { node: unknown; output: number }[] = [];
  const let_go: unknown[] = [];
  const sink = {
    connect: (node: unknown, output = 0) => {
      to.push({ node, output });
      return node;
    },
    disconnect: (node: unknown) => {
      let_go.push(node);
    },
  };
  return { node: sink as unknown as AudioNode, to, let_go };
}

describe("the buzz's sources", () => {
  it("are made as a run starts and let go once it has rested: nothing of them runs at rest", () => {
    const a = standInAudio();
    const t = testTimers();
    const b = new Buzz(() => a.ctx as unknown as BaseAudioContext, buzzGraph, t.timers);
    // the static part alone, until a run: no source
    expect(a.made).toHaveLength(0);
    a.ctx.currentTime = 1;
    b.set(true);
    // the speed, the turn, the drift's two sines, the brushes
    expect(a.made.map((m) => m.kind).sort()).toEqual(["brushes", "oscillator", "oscillator", "oscillator", "speed"]);
    expect(a.made.every((m) => m.started === 1)).toBe(true);
    expect(b.facts().sources).toBe(5);
    // stopped: they run on through the coast, then rest
    a.ctx.currentTime = 2;
    b.set(false);
    expect(a.running()).toBe(5);
    expect(t.waiting.size).toBe(1);
    t.fire();
    expect(a.running()).toBe(0);
    expect(a.made.every((m) => m.stopped !== null && m.disconnected)).toBe(true);
    expect(b.facts()).toEqual({ on: false, gain: 0, sources: 0 });
    // they rest after the envelope has closed, never before
    expect(RESTS_AFTER).toBeGreaterThan(BUZZ.hold + BUZZ.fadeOut);
  });

  it("are kept through a start in the coast, and made anew after rest", () => {
    const a = standInAudio();
    const t = testTimers();
    const b = new Buzz(() => a.ctx as unknown as BaseAudioContext, buzzGraph, t.timers);
    b.set(true);
    b.set(false);
    // started again before they rested: the rest cancelled, the same sources
    b.set(true);
    expect(t.waiting.size).toBe(0);
    expect(a.made).toHaveLength(5);
    expect(a.running()).toBe(5);
    b.set(false);
    t.fire();
    expect(a.running()).toBe(0);
    // a run after rest: a set of its own
    b.set(true);
    expect(a.made).toHaveLength(10);
    expect(a.running()).toBe(5);
    b.dispose();
  });

  it("are let go when the buzz is, and none is left running after many runs", () => {
    const a = standInAudio();
    const t = testTimers();
    const b = new Buzz(() => a.ctx as unknown as BaseAudioContext, buzzGraph, t.timers);
    b.set(true);
    b.dispose();
    expect(a.running()).toBe(0);
    expect(t.waiting.size).toBe(0);
    const c = new Buzz(() => a.ctx as unknown as BaseAudioContext, buzzGraph, t.timers);
    for (let i = 0; i < 6; i++) {
      c.set(true);
      c.set(false);
      t.fire();
    }
    expect(a.made).toHaveLength(5 + 6 * 5);
    expect(a.running()).toBe(0);
    expect(c.facts().sources).toBe(0);
  });

  it("are woken and rested offline as live: a set a run after rest, kept through a start in the coast", () => {
    const calls: string[] = [];
    let awake = false;
    const p = testParam();
    const g: BuzzGraph = {
      envelope: p.param,
      level: testParam().param,
      wake: (when) => {
        if (!awake) calls.push(`wake ${String(when)}`);
        awake = true;
        return testParam().param;
      },
      speed: () => (awake ? testParam().param : null),
      controlled: () => false,
      rest: (when) => {
        calls.push(`rest ${String(when)}`);
        awake = false;
      },
      sources: () => (awake ? 5 : 0),
      stop: () => undefined,
    };
    // two runs well apart: a set each, each rested after its close
    scheduleRuns(g, [0.1, 0.7, 1.1, 1.7]);
    expect(calls).toEqual([
      "wake 0.1",
      `rest ${String(0.7 + RESTS_AFTER)}`,
      "wake 1.1",
      `rest ${String(1.7 + RESTS_AFTER)}`,
    ]);
    // a start in the coast: one set through both runs
    calls.length = 0;
    scheduleRuns(g, [0.1, 0.7, 0.75, 1.3]);
    expect(calls).toEqual(["wake 0.1", `rest ${String(1.3 + RESTS_AFTER)}`]);
  });
});

describe("the buzz as the sound is heard", () => {
  /** A buzz in a stand-in context whose page's sound has a sink: its sets follow the sink's motor. */
  function heardBuzz() {
    const a = standInAudio();
    const sink = standInSink();
    const t = testTimers();
    const b = new Buzz(
      () => a.ctx as unknown as BaseAudioContext,
      (c) => buzzGraph(c, c.destination, () => ({ node: sink.node, output: 1 })),
      t.timers,
    );
    return { a, sink, t, b };
  }

  it("takes the sink's motor, a set woken ahead by the machine's start: no speed of its own, nothing set", () => {
    const { a, sink, b } = heardBuzz();
    a.ctx.currentTime = 1;
    b.set(true);
    // the turn, the drift's two sines, the brushes: the speed is the sink's, through a splitter from its second output
    expect(a.made.map((m) => m.kind).sort()).toEqual(["brushes", "oscillator", "oscillator", "oscillator"]);
    expect(sink.to).toHaveLength(1);
    expect(sink.to[0]?.output).toBe(1);
    expect((sink.to[0]?.node as { kind?: string }).kind).toBe("splitter");
    // neither its speed nor its envelope set here: the sink's motor, as the sound is heard, is the buzz
    b.heard(true);
    b.set(false);
    b.heard(false);
    expect(a.automated()).toBe(0);
    expect(b.facts()).toMatchObject({ sources: 4 });
  });

  it("rests once the machine's vibra and the sink's motor have both stopped, the sink's later stop the one it waits for", () => {
    const { a, sink, t, b } = heardBuzz();
    b.set(true);
    b.heard(true);
    // the machine stops ahead of its sound: the sink's motor still runs, nothing waits to rest
    b.set(false);
    expect(t.waiting.size).toBe(0);
    expect(a.running()).toBe(4);
    // heard stopping: it rests after the close
    b.heard(false);
    expect(t.waiting.size).toBe(1);
    t.fire();
    expect(a.running()).toBe(0);
    expect(a.made.every((m) => m.disconnected)).toBe(true);
    // the sink let go of, its splitter with it
    expect(sink.let_go).toEqual([sink.to[0]?.node]);
    expect((sink.to[0]?.node as { disconnected?: boolean }).disconnected).toBe(true);
    expect(b.facts()).toMatchObject({ on: false, sources: 0 });
  });

  it("wakes a set at an on on the sound's way and keeps it until the motor's own stop is heard", () => {
    const { a, t, b } = heardBuzz();
    // an on said into the sound, not heard yet: a set woken now, silent, nothing set (the sink's motor is the buzz)
    b.ahead(true);
    expect(a.running()).toBe(4);
    // the machine's run over before its sound plays: the set kept while that on is on its way
    b.set(true);
    b.set(false);
    expect(t.waiting.size).toBe(0);
    // heard: the same set
    b.heard(true);
    b.ahead(false);
    expect(t.waiting.size).toBe(0);
    expect(a.made).toHaveLength(4);
    // its stop heard: rested after the close
    b.heard(false);
    expect(t.waiting.size).toBe(1);
    t.fire();
    expect(a.running()).toBe(0);
    expect(a.automated()).toBe(0);
  });

  it("keeps the set through a start heard in the coast, and wakes one at a start heard alone", () => {
    const { a, t, b } = heardBuzz();
    b.set(true);
    b.set(false);
    b.heard(false);
    expect(t.waiting.size).toBe(1);
    // the sink's motor runs again before the rest: kept
    b.heard(true);
    expect(t.waiting.size).toBe(0);
    expect(a.running()).toBe(4);
    // the sound no longer carrying the motor (null) is its stop
    b.heard(null);
    t.fire();
    expect(a.running()).toBe(0);
    // a start heard with no machine's start seen (the page came to the phone late): a set woken
    b.heard(true);
    expect(a.running()).toBe(4);
    expect(a.made).toHaveLength(8);
  });
});
