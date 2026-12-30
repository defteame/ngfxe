// SPDX-License-Identifier: MPL-2.0
// The PCM sink's processor (src/audio-worklet.ts) with the vibra in the sound (src/motor.ts), run on a stand-in of the
// worklet's scope (its base class's port, `registerProcessor`, `sampleRate`, `currentTime`, its own wall clock). Each
// state the core sends is taken where the sound before it plays (the motor's speed and envelope follow from that output
// sample, and the page hears it at that sample's time), or at once where the ring drops that sound unplayed (a key's
// cut, a resync's trim, a flush, sound before the context renders). A state after an overflow stays with its sound; a
// start sent in silence is itself an onset, its sound queued behind it at the machine's spacing however late that sound
// comes (fed and rendered at real time, as a context renders); and the page's port is the first one the page's message
// carries, whenever it comes, never a second or one sent otherwise. An output that starts late, or stands still for a
// while, loses that sound and no more: the delay after it is the usual one. A call's words are heard whole, as late as
// the machine needs and no later. The sound handed over in shared memory
// (src/sound-share.ts) is heard sample for sample as the same sound posted, whatever the core says between.

import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import { CAPACITY, IN_RATE, TARGET } from "../src/audio-ring.ts";
import { GAP_KINDS, WORKLET_CARRY, WORKLET_COUNTER, WORKLET_REPORT } from "../src/generated/protocol.ts";
import { AHEAD, PAGE_PORT } from "../src/motor.ts";
import { pcmMessage } from "../src/pcm.ts";
import { soundMemory } from "../src/sound-share.ts";
import { CoreSound } from "./core-sound.ts";

const RATE = 48_000;
const QUANTUM = 128;
const MODEL = { tauUp: 0.032, tauDown: 0.045, opening: 0.004, hold: 0.05, fadeOut: 0.03, peak: 0.05 };

/** A port as the stand-in has it: what is posted on it kept, whether it was closed. */
interface StandInPort {
  onmessage: ((e: { data: unknown; ports: readonly StandInPort[] }) => void) | null;
  posted: unknown[];
  closed: boolean;
  postMessage(data: unknown): void;
  close(): void;
}

function standInPort(): StandInPort {
  return {
    onmessage: null,
    posted: [],
    closed: false,
    postMessage(data: unknown) {
      this.posted.push(data);
    },
    close() {
      this.closed = true;
    },
  };
}

interface Processor {
  port: StandInPort;
  process(inputs: Float32Array[][], outputs: Float32Array[][], parameters: Record<string, Float32Array>): boolean;
}
type ProcessorClass = new (options?: { processorOptions?: unknown }) => Processor;

const scope = globalThis as unknown as Record<string, unknown>;
let Sink: ProcessorClass;
let wall = 1_000_000;
let quanta = 0;

beforeAll(async () => {
  scope.sampleRate = RATE;
  scope.currentTime = 0;
  scope.AudioWorkletProcessor = class {
    port = standInPort();
  };
  scope.registerProcessor = (_name: string, ctor: ProcessorClass) => {
    Sink = ctor;
  };
  vi.spyOn(Date, "now").mockImplementation(() => wall);
  await import("../src/audio-worklet.ts");
});

afterAll(() => {
  vi.restoreAllMocks();
  for (const k of ["sampleRate", "currentTime", "AudioWorkletProcessor", "registerProcessor"])
    Reflect.deleteProperty(scope, k);
});

beforeEach(() => {
  wall = 1_000_000;
  quanta = 0;
  scope.currentTime = 0;
});

/** The last quantum rendered of the motor's output, its speed and the envelope, and of the sound. */
interface Motor {
  speed: Float32Array;
  level: Float32Array;
  out: Float32Array;
}

/** A processor with the page's motor model, rendered once (so it renders: what comes after is not "before rendering");
 *  `floorS`: what a key leaves queued of a held cushion (left out: the node's default). */
function sink(queueS = 0, floorS?: number, adaptive = false): { p: Processor; render: (n?: number) => Motor } {
  const s = unstarted(queueS, floorS, adaptive);
  s.render();
  return s;
}

/** The same, not rendered yet: its context's device takes no sound so far. */
function unstarted(queueS = 0, floorS?: number, adaptive = false): { p: Processor; render: (n?: number) => Motor } {
  const p = new Sink({ processorOptions: { motor: MODEL } });
  const render = (n = 1): Motor => {
    let last: Motor = {
      speed: new Float32Array(QUANTUM),
      level: new Float32Array(QUANTUM),
      out: new Float32Array(QUANTUM),
    };
    for (let k = 0; k < n; k++) {
      scope.currentTime = (quanta * QUANTUM) / RATE;
      last = { speed: new Float32Array(QUANTUM), level: new Float32Array(QUANTUM), out: new Float32Array(QUANTUM) };
      const params: Record<string, Float32Array> = { queue: new Float32Array([queueS]) };
      if (floorS !== undefined) params.floor = new Float32Array([floorS]);
      if (adaptive) params.adaptive = new Float32Array([1]);
      p.process([], [[last.out], [last.speed, last.level]], params);
      quanta++;
      wall += (QUANTUM * 1000) / RATE;
    }
    return last;
  };
  return { p, render };
}

function send(p: Processor, data: unknown, ports: StandInPort[] = []): void {
  p.port.onmessage?.({ data, ports });
}

/** `n` samples of a steady loud sound, as the core posts them (a 16-byte header, then 16-bit samples). */
function pcm(p: Processor, n: number, v = 8000): void {
  const buf = new ArrayBuffer(16 + n * 2);
  new Int16Array(buf, 16).fill(v);
  send(p, buf);
}

/** The page's port given, as the client gives it. */
function pagePort(p: Processor): StandInPort {
  const port = standInPort();
  send(p, { type: PAGE_PORT }, [port]);
  return port;
}

/** What the page heard: [state code, context time] each (the queued on count apart: `ahead`). */
const heard = (port: StandInPort) => (port.posted as number[][]).filter((m) => m[0] !== AHEAD) as [number, number][];

/** The ons on the sound's way as the page was told them: [context time, ons] each. */
const ahead = (port: StandInPort) =>
  (port.posted as number[][]).filter((m) => m[0] === AHEAD).map(([, t, n]) => [t, n] as [number, number]);

/** The first output sample louder than `over` and the first the motor moves at, output samples from the start (-1: not
 *  yet), as the quanta rendered show them. */
interface Seen {
  sound: number;
  motor: number;
  over: number;
}
const seen = (over = 0.01): Seen => ({ sound: -1, motor: -1, over });

/** `q` quanta rendered, each watched for `s`'s firsts. */
function watch(render: () => Motor, q: number, s: Seen): void {
  for (let k = 0; k < q; k++) {
    const { out, speed } = render();
    const base = (quanta - 1) * QUANTUM;
    if (s.sound < 0) {
      const i = out.findIndex((v) => Math.abs(v) > s.over);
      if (i >= 0) s.sound = base + i;
    }
    if (s.motor < 0) {
      const j = speed.findIndex((v) => v > 0);
      if (j >= 0) s.motor = base + j;
    }
  }
}

/** `n` samples of `v` (0: silence) as the core sends them at real time: 128 a message (8 ms), each followed by the 8 ms
 *  of output it lasts (3 quanta at 48 kHz) — rendered as they come, as a context does, never piled up unrendered —
 *  watched for `s`'s firsts. */
function live(p: Processor, render: () => Motor, n: number, v: number, s: Seen): void {
  for (let left = n; left > 0; left -= 128) {
    pcm(p, Math.min(128, left), v);
    watch(render, 3, s);
  }
}

/** The output sample the next quantum starts at: where a message sent now stands. */
const now = () => quanta * QUANTUM;

/** `got` output samples within the steer's 0.5 % (and the interpolation's few samples) of `want`. */
function near(got: number, want: number): void {
  expect(Math.abs(got - want)).toBeLessThanOrEqual(Math.ceil(want * 0.005) + 3);
}

describe("the vibra on the sound's way", () => {
  it("takes a state where the sound said before it plays, the motor following from that output sample", () => {
    const { p, render } = sink();
    const page = pagePort(p);
    // under twice the goal in all, so no resync trims it: played through
    pcm(p, 1000);
    send(p, "vibra-on");
    pcm(p, 500);
    // the sound primes and plays at a third of an input sample an output sample (a little faster while the fill is
    // past the target: the steer, at most 0.5 %): the 1000th input sample ~3000 output samples on, ~23 quanta
    let on = -1;
    for (let q = 0; q < 40 && on < 0; q++) {
      const i = render().speed.findIndex((s) => s > 0);
      if (i >= 0) on = (quanta - 1) * QUANTUM + i;
    }
    expect(heard(page)).toHaveLength(1);
    const [code, at] = heard(page)[0] ?? [];
    expect(code).toBe(1);
    // primed in the second quantum (the first rendered before any sound); its first two samples taken then
    const start = QUANTUM;
    expect(on - start).toBeGreaterThanOrEqual(Math.floor((998 * 3) / 1.005) - 2);
    expect(on - start).toBeLessThanOrEqual(998 * 3 + 2);
    // the page hears it at that sample's time
    expect(at).toBeCloseTo(on / RATE, 4);
  });

  it("takes the states in sound a key's cut drops at once, the latest winning", () => {
    const { p, render } = sink(1.5);
    const page = pagePort(p);
    // a sound after silence, queued for 1.5 s (the onset): held unplayed while its queue fills
    pcm(p, 3000);
    send(p, "vibra-on");
    pcm(p, 3000);
    send(p, "vibra-off");
    pcm(p, 2000);
    render(4);
    expect(heard(page)).toEqual([]);
    // a key: what is queued dropped back to the target -- the on and the off in it taken, off last
    send(p, "key");
    expect(heard(page).map(([c]) => c)).toEqual([0]);
    expect(render().speed.every((s) => s === 0)).toBe(true);
  });

  it("keeps a state said in the silence before a queued sound at its own lead over that sound, never ahead of the queue", () => {
    const { p, render } = sink(1.5);
    const page = pagePort(p);
    // silence, the vibra's start sent in it -- an onset itself: the silence before it dropped, the queue's wait from
    // it --, 200 samples more of silence, then a sound queued behind it, 1.5 s
    pcm(p, 6000, 0);
    send(p, "vibra-on");
    pcm(p, 200, 0);
    pcm(p, 30000);
    // not taken with the silence the onset dropped: nothing heard while the queue fills
    expect(heard(page)).toEqual([]);
    // the queued stretch plays: the start taken at its own sample, the motor running from there, the sound's first
    // loud sample the 200 samples of silence later (600 at the output's rate, the steer's 0.5 % either way)
    let sound = -1;
    let motor = -1;
    for (let q = 0; q < 20 && sound < 0; q++) {
      const { out, speed } = render();
      const i = out.findIndex((v) => Math.abs(v) > 0.01);
      const j = speed.findIndex((v) => v > 0);
      if (motor < 0 && j >= 0) motor = (quanta - 1) * QUANTUM + j;
      if (i >= 0) sound = (quanta - 1) * QUANTUM + i;
    }
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    const on = (heard(page)[0]?.[1] ?? 0) * RATE;
    expect(Math.abs(motor - on)).toBeLessThanOrEqual(1);
    expect(sound - on).toBeGreaterThanOrEqual(Math.floor(600 / 1.005) - 2);
    expect(sound - on).toBeLessThanOrEqual(Math.ceil(600 * 1.005) + 2);
  });

  it("waits the queue with a start said in silence 2 s ahead of its sound: heard the queue after it, the sound the machine's 2 s after it", () => {
    const { p, render } = sink(1.5);
    const page = pagePort(p);
    const s = seen();
    // at real time: half a second of silence, the vibra's start sent, 2 s more of silence, then a sound
    live(p, render, 8000, 0, s);
    const said = now();
    send(p, "vibra-on");
    live(p, render, 32000, 0, s);
    const came = now();
    live(p, render, 32000, 8000, s);
    // the start the queue after it was sent (its onset), the sound the 2 s the machine put between them after it --
    // the sound's own wait the queue's
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    expect((s.motor - said) / RATE).toBeCloseTo(1.5, 1);
    expect((s.sound - s.motor) / RATE).toBeCloseTo(2, 1);
    expect((s.sound - came) / RATE).toBeCloseTo(1.5, 1);
  });

  it("holds its sound behind a start said in silence however late that sound reaches the sink: the machine's spacing kept", () => {
    const { p, render } = sink(1.5);
    const page = pagePort(p);
    const s = seen();
    // silence at real time: the ring plays it at its target, 50 ms of it held
    live(p, render, 6400, 0, s);
    send(p, "vibra-on");
    // the machine's 16 ms to its sound -- and the sound 170 ms late: nothing comes meanwhile
    live(p, render, 256, 0, s);
    watch(render, 64, s);
    // the start waits with the sound to come, never played out with the silence before it
    expect(heard(page)).toEqual([]);
    const came = now();
    live(p, render, 32000, 8000, s);
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    // the sound the machine's 16 ms after the start (768 output samples), its own wait the queue's
    near(s.sound - s.motor, 768);
    expect((s.sound - came) / RATE).toBeCloseTo(1.5, 1);
  });

  it("keeps a start said in silence 100 ms ahead of its sound 100 ms ahead, both the queue behind the machine", () => {
    const { p, render } = sink(1.5);
    const page = pagePort(p);
    const s = seen();
    live(p, render, 6400, 0, s);
    const said = now();
    send(p, "vibra-on");
    live(p, render, 1600, 0, s);
    const came = now();
    live(p, render, 32000, 8000, s);
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    near(s.sound - s.motor, 4800);
    expect((s.motor - said) / RATE).toBeCloseTo(1.5, 1);
    expect((s.sound - came) / RATE).toBeCloseTo(1.5, 1);
  });

  it("waits the queue with a start said in silence and no sound after it, as a sound would, said on its way at once", () => {
    const { p, render } = sink(1.5);
    const page = pagePort(p);
    const s = seen();
    live(p, render, 6400, 0, s);
    const said = now();
    send(p, "vibra-on");
    // on its way at once: the page readies what follows the motor
    const first = ahead(page)[0];
    expect(first?.[1]).toBe(1);
    expect(Math.abs((first?.[0] ?? -1) * RATE - said)).toBeLessThanOrEqual(QUANTUM);
    live(p, render, 40000, 0, s);
    // heard once the queue's worth of silence after it has come, nothing louder than silence played
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    expect((heard(page)[0]?.[1] ?? 0) - said / RATE).toBeCloseTo(1.5, 1);
    expect(s.sound).toBe(-1);
  });

  it("lets no onset follow a start within 300 ms where it came too soon after a sound to be one: its sound in line", () => {
    const { p, render } = sink(1.5);
    const page = pagePort(p);
    const before = seen();
    live(p, render, 6400, 0, before);
    // a key's own sound at once (never queued), then 288 ms of quiet: under the 300 ms an onset needs
    send(p, "key");
    live(p, render, 3200, 8000, before);
    live(p, render, 4608, 0, before);
    const s = seen();
    const said = now();
    send(p, "vibra-on");
    // its sound 100 ms on: 388 ms of quiet since the key's sound, 100 ms since the start
    live(p, render, 1600, 0, s);
    live(p, render, 16000, 8000, s);
    // both at the target: the start at once, the sound the machine's 100 ms after it -- never the queue later
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    expect((s.motor - said) / RATE).toBeLessThan(0.1);
    near(s.sound - s.motor, 4800);
  });

  it("is no onset with the queue off: at the target at once, its sound the machine's spacing after it", () => {
    const { p, render } = sink(0);
    const page = pagePort(p);
    const s = seen();
    live(p, render, 6400, 0, s);
    const said = now();
    send(p, "vibra-on");
    live(p, render, 1600, 0, s);
    live(p, render, 8000, 8000, s);
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    expect((s.motor - said) / RATE).toBeLessThan(0.1);
    near(s.sound - s.motor, 4800);
  });

  it("is no onset within 300 ms of a key (the key's own vibration): at the target at once", () => {
    const { p, render } = sink(1.5);
    const page = pagePort(p);
    const s = seen();
    live(p, render, 6400, 0, s);
    send(p, "key");
    live(p, render, 128, 0, s);
    const said = now();
    send(p, "vibra-on");
    live(p, render, 3200, 0, s);
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    expect((s.motor - said) / RATE).toBeLessThan(0.1);
  });

  it("is no onset in a queue already held: taken where it was said, the queue behind, its sound in line", () => {
    const { p, render } = sink(1.5);
    const page = pagePort(p);
    // the second sound louder than the first, told apart by it
    const s = seen(0.4);
    // a sound after silence (its onset: the queue held from then on), then quiet
    live(p, render, 6400, 0, s);
    live(p, render, 3200, 8000, s);
    live(p, render, 1600, 0, s);
    const said = now();
    send(p, "vibra-on");
    live(p, render, 1600, 0, s);
    live(p, render, 32000, 20000, s);
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    expect((s.motor - said) / RATE).toBeCloseTo(1.5, 1);
    near(s.sound - s.motor, 4800);
  });

  it("takes the states in a resync's trim at once, at the quantum's first sample", () => {
    const { p, render } = sink();
    const page = pagePort(p);
    pcm(p, 900);
    render();
    pcm(p, 1000);
    send(p, "vibra-on");
    pcm(p, 1000);
    // past twice the goal: trimmed to it, the on in what is dropped
    const { speed } = render();
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    expect(speed[0]).toBeGreaterThan(0);
  });

  it("leaves the latest state at a flush, and says only a change", () => {
    const { p, render } = sink();
    const page = pagePort(p);
    send(p, "vibra-on");
    pcm(p, 1000);
    render(2);
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    // an off then an on behind sound not played yet: flushed, the on is last -- no change heard
    pcm(p, 2000);
    send(p, "vibra-off");
    pcm(p, 500);
    send(p, "vibra-on");
    pcm(p, 500);
    send(p, "flush");
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    // the stream's end after the flush: at once
    send(p, "vibra-none");
    expect(heard(page).map(([c]) => c)).toEqual([1, -1]);
    // the motor lets go: it coasts down and closes
    const { speed, level } = render(60);
    expect(speed.at(-1)).toBeLessThan(0.01);
    expect(level.at(-1)).toBe(0);
  });

  it("keeps a state after an overflow where its sound is", () => {
    const { p, render } = sink();
    const page = pagePort(p);
    // more than the ring holds at once: the rest is not stored
    pcm(p, CAPACITY + 4000);
    send(p, "vibra-on");
    // the burst trimmed to the target, the on behind all that was stored: heard once the target has played -- at the
    // end of the sound it came after, the 4000 samples never stored not counted
    let rendered = 0;
    while (heard(page).length === 0 && rendered < 100) {
      render();
      rendered++;
    }
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    const playedS = ((rendered - 1) * QUANTUM) / RATE;
    expect(playedS).toBeGreaterThan(TARGET / IN_RATE - 0.01);
    expect(playedS).toBeLessThan(TARGET / IN_RATE + 0.01);
  });

  it("says an on on the sound's way at once, and none from the time its sample plays, after the state it brings", () => {
    const { p, render } = sink(1.5);
    const page = pagePort(p);
    // a sound after silence, queued for 1.5 s: the on sent in it is counted at once, nothing heard while it waits
    pcm(p, 6000, 0);
    pcm(p, 3000);
    const said = scope.currentTime as number;
    send(p, "vibra-on");
    expect(ahead(page)).toEqual([[said, 1]]);
    pcm(p, 30000);
    expect(heard(page)).toEqual([]);
    // its sample plays: the on heard, and none queued from that same sample's time, reported after it
    for (let q = 0; q < 400 && heard(page).length === 0; q++) render();
    const [code, at] = heard(page)[0] ?? [];
    expect(code).toBe(1);
    expect(ahead(page)).toEqual([
      [said, 1],
      [at, 0],
    ]);
    const posted = page.posted as number[][];
    expect(posted.findIndex((m) => m[0] === 1)).toBeLessThan(posted.findIndex((m) => m[0] === AHEAD && m[2] === 0));
  });

  it("counts every on on the way, each let go of as its sample plays or the ring lets it go", () => {
    const { p, render } = sink();
    const page = pagePort(p);
    // under twice the goal in all, so no resync trims it
    pcm(p, 500);
    send(p, "vibra-on");
    pcm(p, 200);
    send(p, "vibra-off");
    pcm(p, 200);
    send(p, "vibra-on");
    pcm(p, 200);
    // two ons on the way (the off between them not counted)
    expect(ahead(page).map(([, n]) => n)).toEqual([1, 2]);
    // the first played
    for (let q = 0; q < 200 && heard(page).length === 0; q++) render();
    expect(ahead(page).map(([, n]) => n)).toEqual([1, 2, 1]);
    // the rest flushed: none on the way, at once -- the off and the on in it taken, the on the latest: no change heard
    send(p, "flush");
    expect(ahead(page).map(([, n]) => n)).toEqual([1, 2, 1, 0]);
    expect(heard(page).map(([c]) => c)).toEqual([1]);
  });

  it("takes the states in what it drops before the context renders at once", () => {
    const p = new Sink({ processorOptions: { motor: MODEL } });
    const page = pagePort(p);
    pcm(p, 2000);
    send(p, "vibra-on");
    pcm(p, 100);
    // not rendering yet: only the newest target's worth kept, the on in what went
    pcm(p, TARGET);
    expect(heard(page).map(([c]) => c)).toEqual([1]);
  });
});

describe("two channels", () => {
  /** A chunk of `n` samples a side, `l` on the left and `r` on the right (the header's channels: 2). */
  const pair = (p: Processor, n: number, l: number, r: number) => {
    const buf = new ArrayBuffer(16 + n * 4);
    new Uint8Array(buf)[1] = 2;
    const at = new Int16Array(buf, 16);
    for (let i = 0; i < n; i++) {
      at[2 * i] = l;
      at[2 * i + 1] = r;
    }
    send(p, buf);
  };
  /** One quantum on `channels` outputs. */
  const quantum = (p: Processor, channels: number): Float32Array[] => {
    const out = Array.from({ length: channels }, () => new Float32Array(QUANTUM));
    scope.currentTime = (quanta * QUANTUM) / RATE;
    p.process([], [out], { queue: new Float32Array([0]) });
    quanta++;
    wall += (QUANTUM * 1000) / RATE;
    return out;
  };

  it("each is heard on its own side, and one channel is their mean", () => {
    for (const channels of [2, 1]) {
      const { p } = sink();
      pair(p, 2 * TARGET, 16384, -8192);
      const out = quantum(p, channels);
      const want = channels === 2 ? [0.5, -0.25] : [0.125];
      expect(out.map((o) => o[QUANTUM - 1])).toEqual(want);
    }
  });

  it("a chunk of one channel is the same on both sides, after two as before", () => {
    const { p } = sink();
    // no more than twice the target, or the ring trims it
    pcm(p, TARGET / 2, 8192);
    pair(p, TARGET / 2, 0, 16384);
    pcm(p, TARGET, 8192);
    const heard: string[] = [];
    for (let k = 0; k < (1.5 * TARGET * RATE) / IN_RATE / QUANTUM; k++) {
      const [l, r] = quantum(p, 2);
      const at = `${String(l?.[QUANTUM - 1])} ${String(r?.[QUANTUM - 1])}`;
      if (heard.at(-1) !== at) heard.push(at);
    }
    expect(heard).toEqual(["0.25 0.25", "0 0.5", "0.25 0.25"]);
  });

  // The digest is of what the player of one channel gave over the same calls: a chunk each 10 ms, a pause in which the
  // ring runs dry, and the start after it.
  it("a phone of one channel sounds as it did, sample for sample, on one side and on two", () => {
    for (const channels of [1, 2]) {
      const { p } = sink();
      let noise = 1;
      let digest = 0x811c9dc5;
      let sent = 0;
      for (let k = 0; k < 600; k++) {
        const ms = (k * QUANTUM * 1000) / RATE;
        for (; sent * 10 <= ms; sent++) {
          if (sent >= 70 && sent < 90) continue;
          const buf = new ArrayBuffer(16 + 320);
          const at = new Int16Array(buf, 16);
          for (let i = 0; i < 160; i++) {
            noise = (Math.imul(noise, 1103515245) + 12345) | 0;
            at[i] = noise >> 16;
          }
          send(p, buf);
        }
        const out = quantum(p, channels);
        expect(out[1] ?? out[0]).toEqual(out[0]);
        for (const b of new Uint8Array(out[0]?.buffer ?? new ArrayBuffer(0)))
          digest = Math.imul(digest ^ b, 0x01000193);
      }
      expect(digest >>> 0).toBe(0xa1909742);
    }
  });

  it("two channels count as many samples as one, and one side alone is sound", () => {
    const { p, render } = sink();
    pair(p, 2 * TARGET, 0, 8000);
    render(100);
    const { p: q, render: other } = sink();
    pcm(q, 2 * TARGET, 8000);
    other(100);
    const last = (x: Processor) => x.port.posted.filter((m) => m instanceof ArrayBuffer || Array.isArray(m)).at(-1);
    expect(last(p)).toEqual(last(q));
  });
});

describe("the page's port", () => {
  it("is taken when the page's message comes after the core's, and hears the state as it stands", () => {
    const { p, render } = sink();
    send(p, "vibra-on");
    pcm(p, 1000);
    render(2);
    const page = pagePort(p);
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    send(p, "vibra-off");
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    render(30);
    expect(heard(page).map(([c]) => c)).toEqual([1, 0]);
  });

  it("is the first the page's message carries: a second, or a port sent otherwise, is closed unheard", () => {
    const { p, render } = sink();
    const page = pagePort(p);
    const second = pagePort(p);
    const foreign = standInPort();
    send(p, { type: "something else" }, [foreign]);
    const pair = [standInPort(), standInPort()];
    send(p, { type: PAGE_PORT }, pair);
    send(p, "vibra-on");
    render();
    expect(heard(page).map(([c]) => c)).toEqual([1]);
    for (const other of [second, foreign, ...pair]) {
      expect(other.closed).toBe(true);
      expect(other.posted).toEqual([]);
    }
    expect(page.closed).toBe(false);
  });

  it("hears the ons on the sound's way as they stand when it is taken after the core's messages", () => {
    const { p } = sink(1.5);
    // a queued sound, its on not played yet
    pcm(p, 6000, 0);
    pcm(p, 3000);
    send(p, "vibra-on");
    pcm(p, 3000);
    const page = pagePort(p);
    expect(ahead(page).map(([, n]) => n)).toEqual([1]);
    expect(heard(page)).toEqual([]);
  });

  it("hears nothing before a state is carried", () => {
    const { p } = sink();
    const page = pagePort(p);
    pcm(p, 500);
    expect(heard(page)).toEqual([]);
  });
});

describe("the queue's cushion", () => {
  it("goes in a silence past its first second once the machine keeps up: the next sound in step, none queued till a run dry", () => {
    const { p, render } = sink(1.5);
    // silence, then an 11 s sound: queued 1.5 s behind its sending, then kept up with
    live(p, render, 6000, 0, seen());
    live(p, render, 16_000 * 11, 8000, seen());
    // three seconds of silence: the first kept whole, the rest not while the ring holds more than its target
    live(p, render, 16_000 * 3, 0, seen());
    // the next sound plays at once, in step with its sending (the target's 50 ms ahead of it, 2,400 output samples)
    const at = now();
    const s1 = seen();
    live(p, render, 16_000, 8000, s1);
    expect(s1.sound - at).toBeLessThan(3 * TARGET * 3);
    // a run dry (400 ms rendered with nothing sent) arms the queue again: a sound after a silence queues 1.5 s
    watch(render, 150, seen());
    live(p, render, 6000, 0, seen());
    const at2 = now();
    const s2 = seen();
    live(p, render, 16_000 * 2, 8000, s2);
    expect(s2.sound - at2).toBeGreaterThan(1.4 * RATE);
  });
});

/** The worklet's last counters report: [underruns, trims] so far. */
function runsAndTrims(p: Processor): [number, number] {
  const r = [...p.port.posted]
    .reverse()
    .find((m): m is Float64Array => m instanceof Float64Array && m[0] === WORKLET_REPORT.counters);
  return [r?.[WORKLET_COUNTER.underrun_events] ?? 0, r?.[WORKLET_COUNTER.trims] ?? 0];
}

/** `n` samples of `v` sent at `rate` times real time (128 a message), each message followed by 8 ms of output. */
function paced(p: Processor, render: () => Motor, n: number, v: number, rate: number): void {
  const per = Math.round(128 * rate);
  for (let left = n; left > 0; left -= per) {
    pcm(p, Math.min(per, left), v);
    watch(render, 3, seen());
  }
}

describe("a bursty row's cushion", () => {
  it("stays where each photo's slow second is paid back: no slow second runs dry, no catch-up is trimmed", () => {
    const { p, render } = sink(1.5);
    // silence, the first shutter queued 1.5 s behind, silence while the cushion fills
    live(p, render, 6000, 0, seen());
    live(p, render, 5120, 8000, seen());
    live(p, render, 51_200, 0, seen());
    const [runs0, trims0] = runsAndTrims(p);
    // five photos 6 s apart: the photo's second at 0.55x, paid back at 1.45x, the shutter, silence to the next
    for (let k = 0; k < 5; k++) {
      paced(p, render, 8800, 0, 0.55);
      paced(p, render, 23_200, 0, 1.45);
      live(p, render, 5120, 8000, seen());
      live(p, render, 58_880, 0, seen());
    }
    expect(runsAndTrims(p)).toEqual([runs0, trims0]);
  });
});

describe("a late key sound", () => {
  it("plays the response when the input is still close to the key", () => {
    const { p, render } = sink(1.5);
    send(p, "key");
    live(p, render, 1600, 0, seen());
    wall += 400;
    const s = seen();
    live(p, render, 3200, 8000, s);
    expect(s.sound, "late key sound").toBeGreaterThanOrEqual(0);
  });

  it("keeps the last sample of the key interval even when it is inside a packet", () => {
    const { p, render } = sink(1.5);
    send(p, "key");
    live(p, render, 4700, 0, seen());
    wall += 400;
    const buf = new ArrayBuffer(16 + 2 * 1300);
    new Int16Array(buf, 16).fill(8000, 99);
    send(p, buf);
    const s = seen();
    watch(render, 50, s);
    expect(s.sound).toBeGreaterThanOrEqual(0);
  });

  it("queues a later sound when the 300 ms of input expire inside a packet", () => {
    const { p, render } = sink(1.5);
    send(p, "key");
    live(p, render, 4700, 0, seen());
    wall += 400;
    const buf = new ArrayBuffer(16 + 2 * 1300);
    new Int16Array(buf, 16).fill(8000, 100);
    send(p, buf);
    const s = seen();
    watch(render, 50, s);
    expect(s.sound).toBe(-1);
  });

  it("lets a late key response start with vibration", () => {
    const { p, render } = sink(1.5);
    send(p, "key");
    wall += 400;
    send(p, "vibra-on");
    const s = seen();
    live(p, render, 3200, 0, s);
    expect(s.motor).toBeGreaterThanOrEqual(0);
  });

  it("forgets the key's remaining input on a flush", () => {
    const { p, render } = sink(1.5);
    send(p, "key");
    send(p, "flush");
    wall += 400;
    const s = seen();
    live(p, render, 3200, 8000, s);
    expect(s.sound).toBe(-1);
  });
});

describe("a run's key floor", () => {
  it("keeps that much of a held cushion at a key: the next sound comes that much later, against at once by default", () => {
    for (const [floorS, lateMs] of [
      [undefined, 50],
      [0.25, 250],
    ] as const) {
      const { p, render } = sink(1.5, floorS);
      // silence, a sound queued 1.5 s behind its sending and kept up with
      live(p, render, 6000, 0, seen());
      live(p, render, 16_000 * 3, 8000, seen());
      // a key: what is queued cut back to the floor; then a louder sound, heard that much after its sending
      send(p, "key");
      const at = now();
      const s = seen(0.4);
      live(p, render, 8000, 16_000, s);
      expect(Math.abs((s.sound - at) / RATE - lateMs / 1000)).toBeLessThan(0.03);
    }
  });
});

/** A sound of 2.1 s that begins with 104 ms too low to be loud, as `live` sends it: when each of the two is first heard. */
function beginsFaint(p: Processor, render: () => Motor): { faint: Seen; loud: Seen } {
  const faint = seen(0.002);
  const loud = seen(0.1);
  for (const [n, v] of [
    [1664, 100],
    [16_000 * 2, 8000],
  ] as const)
    for (let left = n; left > 0; left -= 128) {
      pcm(p, 128, v);
      for (let k = 0; k < 3; k++) {
        const { out } = render();
        for (const s of [faint, loud]) {
          const i = out.findIndex((x) => Math.abs(x) > s.over);
          if (s.sound < 0 && i >= 0) s.sound = now() - QUANTUM + i;
        }
      }
    }
  return { faint, loud };
}

describe("a sound that begins faint", () => {
  it("waits for the queue with its beginning, and is heard in one piece", () => {
    const { p, render } = sink(1.5);
    live(p, render, 6000, 0, seen());
    const at = now();
    const { faint, loud } = beginsFaint(p, render);
    near(faint.sound - at, 1.5 * RATE);
    near(loud.sound - faint.sound, 0.104 * RATE);
  });

  it("is a key's own right after one: heard at once, and in one piece", () => {
    const { p, render } = sink(1.5);
    live(p, render, 6000, 0, seen());
    send(p, "key");
    const at = now();
    const { faint, loud } = beginsFaint(p, render);
    expect(faint.sound - at).toBeLessThan(0.1 * RATE);
    near(loud.sound - faint.sound, 0.104 * RATE);
  });

  it("is heard to its end where nothing in it is loud, however long the machine has kept up", () => {
    const { p, render } = sink(1.5);
    live(p, render, 16_000 * 12, 0, seen());
    const at = now();
    let first = -1;
    let played = 0;
    for (let sent = 0; sent < 16_000 * 6; sent += 128) {
      pcm(p, 128, sent < 16_000 * 4 ? 100 : 0);
      for (let k = 0; k < 3; k++) {
        const { out } = render();
        const n = out.filter((v) => v > 0.002).length;
        if (first < 0 && n > 0) first = now() - QUANTUM + out.findIndex((v) => v > 0.002);
        played += n;
      }
    }
    near(first - at, 1.5 * RATE);
    near(played, 4 * RATE);
  });
});

describe("an adaptive queue", () => {
  it("plays a sound at once, in step, until a run dry arms the queue: the next sound after a silence queues", () => {
    const { p, render } = sink(1.5, undefined, true);
    live(p, render, 6000, 0, seen());
    const at = now();
    const s = seen();
    live(p, render, 16_000, 8000, s);
    expect(s.sound - at).toBeLessThan(3 * TARGET * 3);
    // a run dry (400 ms rendered with nothing sent) arms the queue
    watch(render, 150, seen());
    live(p, render, 6000, 0, seen());
    const at2 = now();
    const s2 = seen();
    live(p, render, 16_000 * 2, 8000, s2);
    expect(s2.sound - at2).toBeGreaterThan(1.4 * RATE);
  });

  it("queues the next sound after a flush, its faint beginning too, where the core says so, and only then", () => {
    for (const [told, atLeast, atMost] of [
      [false, 0, 0.15],
      [true, 1.4, 1.6],
    ] as const) {
      const { p, render } = sink(1.5, undefined, true);
      live(p, render, 6000, 0, seen());
      send(p, "flush");
      if (told) send(p, "queue");
      const at = now();
      const { faint, loud } = beginsFaint(p, render);
      expect((faint.sound - at) / RATE).toBeGreaterThanOrEqual(atLeast);
      expect((faint.sound - at) / RATE).toBeLessThan(atMost);
      // whole where the core says so; in step, what is past the target's fill may go as a silence's rest does
      expect((loud.sound - faint.sound) / RATE).toBeLessThan(0.106);
      if (told) expect((loud.sound - faint.sound) / RATE).toBeGreaterThan(0.102);
      // the next flush forgets it
      send(p, "flush");
      const at2 = now();
      const s2 = seen();
      live(p, render, 16_000 * 2, 8000, s2);
      expect((s2.sound - at2) / RATE).toBeLessThan(0.15);
    }
  });
});

describe("a soft place in a sound that goes on", () => {
  // what is played after three loud seconds and before a key cuts the queue, then, seconds of loud sound later, before
  // three loud seconds more, 24 ms a letter (`L` loud, `s` soft, `1` the softest there is, `0` silence, `x` silence with
  // a stray sample, `d` 120 ms in which nothing comes), and how many sounds wait for their queue after the key: the rows
  // of the desktop's output's test and of the driver's model's (`native::audio`, `driver::census`)
  const ROWS: [string, number, string, number][] = [
    // a soft place plays on, however soft
    ["", 1, "ssssssssssssssss", 0],
    ["", 1, "1111111111111111", 0],
    // a silence is one, a stray sample in it or not, before a loud sound and before a soft beginning
    ["", 1, "0000000000000000", 1],
    ["", 1, "0000000x00000000", 1],
    ["", 1, "0000000000000000ssssssssssssssss", 1],
    // two run drys are a hiccup; three, or a held cushion short, and the machine fell behind: a soft place buys one
    ["", 1, "LLLLdLLLLdLLLLssssssssssssssss", 0],
    ["", 1, "LLLLdLLLLdLLLLLLLLLLdddLLLLLLLLLLssssssssssssssss", 1],
    ["dL", 1, "ssssssssssssssss", 1],
    // the sound after a later silence queues, but not where the machine had kept up: in step from the soft place on
    ["", 1, "ssssssssssssssssLLLL0000000000000000", 1],
    ["", 11, "ssssssssssssssssLLLL0000000000000000", 0],
  ];
  const LEVEL: Record<string, number> = { L: 1000, s: 100, "1": 1 };

  for (const [before, seconds, between, waits] of ROWS) {
    it(`${between}${before && " after a stretch short of sound"}, ${seconds} s after a key: ${waits} wait(s)`, () => {
      const { p, render } = sink(1.5);
      let nothing = 0;
      const watched = (n: number) => {
        for (let k = 0; k < n; k++) nothing = render().out.every((v) => v === 0) ? nothing + 1 : 0;
      };
      const play = (script: string) => {
        for (const c of script) {
          if (c === "d") {
            watched(45);
            continue;
          }
          for (let at = 0; at < 384; at += 128) {
            const buf = new ArrayBuffer(16 + 2 * 128);
            const s = new Int16Array(buf, 16);
            for (let i = 0; i < s.length; i++) {
              if (c === "x" && at + i === 200) s[i] = 65;
              else s[i] = (LEVEL[c] ?? 0) * (i % 2 === 0 ? 1 : -1);
            }
            send(p, buf);
            watched(3);
          }
        }
      };
      play("0".repeat(16) + "L".repeat(126) + before);
      send(p, "key");
      p.port.posted.length = 0;
      play("L".repeat(42 * seconds) + between + "L".repeat(126));
      const gaps = (p.port.posted as Float64Array[]).filter((m) => m[0] === WORKLET_REPORT.gaps);
      const kinds = gaps.flatMap((m) => [...m].slice(1).filter((_, i) => i % 3 === 2));
      expect(kinds.filter((k) => k === GAP_KINDS.queue_wait)).toHaveLength(waits);
      expect(nothing, "it plays again").toBe(0);
    });
  }
});

describe("a machine that stops again and again", () => {
  // a loud sound in which the machine stands still for a quarter of a second, makes it up at once and goes on for two
  // seconds, four times: the queue (s), whether in a call, and how many of the stops are heard: the rows of the
  // desktop's output's test and of the driver's model's (`native::audio`, `driver::census`). A call holds what it needs
  // by rules of its own, and goes on holding it
  const ROWS: [number, boolean, number][] = [
    [1.5, false, 1],
    [0.4, false, 1],
    [1.5, true, 1],
    [0, false, 4],
  ];

  for (const [queue, talk, stops] of ROWS) {
    it(`queue ${queue} s${talk ? ", in a call" : ""}: ${stops} heard, and no delay ${talk ? "past what it needs" : "stays"}`, () => {
      const { p, render } = sink(queue);
      if (talk) send(p, "talk-on");
      const four = () => {
        for (const ms of [250, 200, 200, 200]) {
          watch(render, Math.round((ms * RATE) / 1000 / QUANTUM), seen());
          pcm(p, ms * 16);
          live(p, render, 32_000, 8000, seen());
        }
      };
      // how much later than its sending a louder sound is heard, ms
      const delay = () => {
        const at = now();
        const s = seen(0.4);
        live(p, render, 8000, 16_000, s);
        return (s.sound - at) / (RATE / 1000);
      };
      live(p, render, 6400, 0, seen());
      live(p, render, 64_000, 8000, seen());
      send(p, "key");
      const [runs, trims] = runsAndTrims(p);
      four();
      const covered = stops === 1;
      // the key's own cut comes with it, where a queue was held
      expect(runsAndTrims(p)).toEqual([runs + stops, trims + (covered ? 1 : 4)]);
      const late = delay();
      expect(late).toBeGreaterThan(covered ? 180 : 20);
      expect(late).toBeLessThan(covered ? 280 : 100);
      // a key's sound isn't behind it
      live(p, render, 8000, 8000, seen());
      send(p, "key");
      expect(delay()).toBeLessThan(60);
      // and a cover not needed any more is gone after a while
      live(p, render, 8000, 8000, seen());
      four();
      live(p, render, 16_000 * 72, 8000, seen());
      expect(delay()).toBeLessThan(talk ? 340 : 100);
      expect(runsAndTrims(p)[0]).toBe(runs + 2 * stops);
    });
  }

  // a sound the machine makes at a third of its time, 32 ms every 96 ms, for six seconds after a key: how often it
  // stops. In the key's own interval, 300 ms of sound, in a call a second, it waits for no more than the target
  const SLOW: [number, boolean, number][] = [
    [1.5, false, 11],
    [0.1, false, 16],
    [1.5, true, 19],
    [0, false, 31],
  ];

  for (const [queue, talk, stops] of SLOW) {
    it(`a machine far too slow, queue ${queue} s${talk ? ", in a call" : ""}: ${stops} stops`, () => {
      const { p, render } = sink(queue);
      if (talk) send(p, "talk-on");
      live(p, render, 6400, 0, seen());
      live(p, render, 64_000, 8000, seen());
      send(p, "key");
      const from = runsAndTrims(p)[0];
      let silent = 0;
      const slow = (times: number) => {
        for (let k = 0; k < times; k++) {
          pcm(p, 512);
          for (let i = 0; i < 36; i++) silent += render().out.every((v) => v === 0) ? 1 : 0;
        }
      };
      slow(63);
      expect(runsAndTrims(p)[0] - from).toBe(stops);
      // the same silence in all, about two thirds
      expect(silent / (63 * 36)).toBeGreaterThan(0.58);
      expect(silent / (63 * 36)).toBeLessThan(0.7);
      // and a key's sound waits for the target's worth alone
      slow(1);
      send(p, "key");
      pcm(p, 800, 16_000);
      let loudest = 0;
      for (let i = 0; i < 19; i++) loudest = Math.max(loudest, ...render().out);
      expect(loudest).toBeGreaterThan(0.4);
    });
  }

  for (const talk of [false, true]) {
    it(`a key's tone waits for the target alone, however often the sound before it stopped${talk ? ", in a call" : ""}`, () => {
      const { p, render } = sink(1.5);
      if (talk) send(p, "talk-on");
      live(p, render, 6400, 0, seen());
      live(p, render, 16_000, 8000, seen());
      send(p, "key");
      const from = runsAndTrims(p)[0];
      const loudest = (n: number) => {
        let most = 0;
        for (let i = 0; i < n; i++) most = Math.max(most, ...render().out);
        return most;
      };
      // two stops
      for (let k = 0; k < 2; k++) {
        live(p, render, 6400, 8000, seen());
        watch(render, 150, seen());
      }
      send(p, "key");
      // the tone comes in two pieces, the ring run dry between them: each is heard as soon as the target is there
      for (let k = 0; k < 2; k++) {
        pcm(p, 800, 16_000);
        expect(loudest(19)).toBeGreaterThan(0.4);
        watch(render, 20, seen());
      }
      live(p, render, 3200, 0, seen());
      expect(runsAndTrims(p)[0] - from).toBeGreaterThanOrEqual(4);
    });
  }

  it("a sound after a silence waits for its queue as before, and plays with it", () => {
    const { p, render } = sink(1.5);
    live(p, render, 6400, 0, seen());
    live(p, render, 64_000, 8000, seen());
    send(p, "key");
    live(p, render, 16_000, 8000, seen());
    watch(render, 94, seen());
    pcm(p, 4000);
    live(p, render, 16_000, 8000, seen());
    live(p, render, 6400, 0, seen());
    const at = now();
    const s = seen(0.4);
    live(p, render, 32_000, 16_000, s);
    near(s.sound - at, 1.5 * RATE);
  });
});

describe("an output put in place of another", () => {
  /** Where the ring it goes on from stands, as the core says it, then the sound still to play. */
  const carry = (p: Processor, queued: number, goal: number, sinceLoud = 0, calm = false, rested = sinceLoud > 0) => {
    const v = new Float64Array(Object.keys(WORKLET_CARRY).length);
    v[WORKLET_CARRY.goal] = goal;
    v[WORKLET_CARRY.since_loud] = sinceLoud;
    v[WORKLET_CARRY.calm] = calm ? 1 : 0;
    v[WORKLET_CARRY.rested] = rested ? 1 : 0;
    send(p, v);
    pcm(p, queued, sinceLoud > 0 ? 0 : 8000);
  };
  /** From a sound's sending to its hearing, output samples: a louder one, over what played so far. */
  const behind = (p: Processor, render: () => Motor) => {
    const at = now();
    const s = seen(0.4);
    live(p, render, 2 * IN_RATE, 16_000, s);
    expect(s.sound).toBeGreaterThan(at);
    return s.sound - at;
  };
  const QUEUE = 1.5 * IN_RATE;

  for (const [name, made] of [
    ["one that renders already", sink],
    ["one not rendering yet", unstarted],
  ] as const) {
    it(`${name}: goes on at once where the sound was in step, a sound after a silence queued as before`, () => {
      const { p, render } = made(1.5);
      carry(p, TARGET, TARGET);
      const s = seen();
      watch(render, 2, s);
      expect(s.sound).toBeGreaterThanOrEqual(0);
      expect(behind(p, render)).toBeLessThan(3 * TARGET * 1.2);
      live(p, render, 6000, 0, seen());
      const at = now();
      const s2 = seen();
      live(p, render, 2 * IN_RATE, 8000, s2);
      expect(s2.sound - at).toBeGreaterThan(1.4 * RATE);
    });

    it(`${name}: goes on at once with the cushion of a queued sound, as far behind its sending as it was`, () => {
      const { p, render } = made(1.5);
      carry(p, QUEUE, QUEUE);
      const s = seen();
      watch(render, 2, s);
      expect(s.sound).toBeGreaterThanOrEqual(0);
      near(behind(p, render), 1.5 * RATE);
      expect(runsAndTrims(p)).toEqual([0, 0]);
    });

    it(`${name}: plays the next sound at once where the cushion was let go`, () => {
      const { p, render } = made(1.5);
      carry(p, TARGET, TARGET, 20_000, true);
      live(p, render, 6000, 0, seen());
      expect(behind(p, render)).toBeLessThan(3 * TARGET * 1.2);
    });
  }

  it("goes on over a soft place the change fell in", () => {
    for (const rested of [false, true]) {
      const { p, render } = sink(1.5);
      carry(p, TARGET, TARGET, 6000, false, rested);
      const at = now();
      const s = seen();
      live(p, render, 2 * IN_RATE, 8000, s);
      if (rested) expect(s.sound - at).toBeGreaterThan(1.4 * RATE);
      else expect(s.sound - at).toBeLessThan(3 * TARGET * 1.2);
    }
  });

  it("goes on filling a queue begun, no shorter than it was chosen", () => {
    const { p, render } = sink(1.5);
    carry(p, 0.5 * IN_RATE, QUEUE);
    const at = now();
    const s = seen();
    live(p, render, 2 * IN_RATE, 8000, s);
    // the other second, to a message (8 ms)
    expect(s.sound - at).toBeGreaterThan(0.99 * RATE);
    expect(s.sound - at).toBeLessThan(1.02 * RATE);
  });

  it("keeps the newest of the sound where it starts late: no further behind", () => {
    const { p, render } = unstarted(1.5);
    carry(p, QUEUE, QUEUE);
    for (let t = 0; t < 1000; t += 8) {
      pcm(p, 128);
      wall += 8;
    }
    const late = behind(p, render);
    expect(late).toBeGreaterThan(1.47 * RATE);
    expect(late).toBeLessThan(1.52 * RATE);
  });

  it("queues the sound as after a silence where the core says nothing", () => {
    const { p, render } = sink(1.5);
    expect(behind(p, render)).toBeGreaterThan(1.4 * RATE);
  });
});

describe("an output that starts late or stands still", () => {
  const LOUD = 16_000;
  /** `ms` of a steady sound (0: silence) sent at real time and nothing rendered: the device takes no sound. */
  const untaken = (p: Processor, ms: number, v = 8000) => {
    for (let t = 0; t < ms; t += 8) {
      pcm(p, 128, v);
      wall += 8;
    }
  };
  /** From a sound's sending to its hearing, milliseconds: a louder one, sent at real time after what played so far. */
  const delay = (p: Processor, render: () => Motor) => {
    const from = quanta * QUANTUM;
    const s = seen(0.4);
    live(p, render, 2 * IN_RATE, LOUD, s);
    live(p, render, IN_RATE / 4, 8000, seen());
    expect(s.sound).toBeGreaterThan(from);
    return ((s.sound - from) * 1000) / RATE;
  };
  const usual = (TARGET * 1000) / IN_RATE;

  for (const [name, queueS, adaptive] of [
    ["no queue", 0, false],
    ["the adaptive queue", 1.5, true],
  ] as const) {
    it.each([1000, 1700, 8000])(`${name}: is heard at the usual delay once it starts %i ms late`, (late) => {
      const { p, render } = unstarted(queueS, undefined, adaptive);
      untaken(p, late);
      live(p, render, IN_RATE / 5, 8000, seen());
      expect(delay(p, render)).toBeLessThan(usual + 20);
      live(p, render, 10 * IN_RATE, 8000, seen());
      expect(delay(p, render)).toBeLessThan(usual + 20);
    });

    it.each([1700, 8000])(`${name}: the same where it takes one buffer and stands still for %i ms`, (late) => {
      const { p, render } = sink(queueS, undefined, adaptive);
      untaken(p, late);
      live(p, render, IN_RATE / 5, 8000, seen());
      expect(delay(p, render)).toBeLessThan(usual + 20);
    });

    it.each([400, 1700, 8000])(
      `${name}: the same where it stops for %i ms as it plays (a suspend, a resume)`,
      (still) => {
        const { p, render } = sink(queueS, undefined, adaptive);
        live(p, render, 2 * IN_RATE, 8000, seen());
        untaken(p, still);
        live(p, render, IN_RATE / 5, 8000, seen());
        expect(delay(p, render)).toBeLessThan(usual + 20);
      },
    );
  }

  it.each([0, 1700, 2900, 8000])(
    "a queue the person set stays that long where the output takes one buffer and stands still for %i ms",
    (still) => {
      const { p, render } = sink(1.5);
      untaken(p, 400, 0);
      untaken(p, still);
      live(p, render, 3 * IN_RATE, 8000, seen());
      const ms = delay(p, render);
      expect(ms).toBeGreaterThan(1450);
      expect(ms).toBeLessThan(1550);
    },
  );
});

describe("a call", () => {
  const WORD = 1.6 * IN_RATE;
  const ROUND = 2 * IN_RATE; // a word and a quiet of 0.4 s
  const level = (n: number) => 3000 + 1100 * n;
  /** A word as it is heard: how long after its sending it begins, the silence inside it and what of it is not played,
   *  milliseconds. */
  interface Word {
    late: number;
    broken: number;
    missing: number;
  }
  /** `n` words sent at `pace` of real time, each at a level of its own; at each of `stalls` (seconds) nothing comes for
   *  `ms`, then all of it at once. `at`: what is said to the sink before the word of that number. */
  function talk(
    s: ReturnType<typeof sink>,
    n: number,
    pace = 1,
    stalls: number[] = [],
    ms = 0,
    at: [number, string][] = [],
  ) {
    const { p, render } = s;
    const words = Array.from({ length: n }, () => ({ sent: 0, first: 0, last: 0, heard: 0 }));
    let sent = 0;
    let before = 0;
    const start = now();
    while ((now() - start) / RATE < (n * 2) / pace + 3) {
      const t = (now() - start) / RATE;
      const held = stalls.some((from) => t >= from && t < from + ms / 1000);
      const due = held ? sent : Math.min(n * ROUND, Math.floor((t + 0.008) * pace * IN_RATE));
      while (sent < due) {
        const word = Math.floor(sent / ROUND);
        const within = sent % ROUND;
        if (within === 0) {
          const w = words[word];
          if (w) w.sent = now();
          for (const [, what] of at.filter(([before]) => before === word)) send(p, what);
        }
        const loud = within < WORD;
        const end = word * ROUND + (loud ? WORD : ROUND);
        pcm(p, Math.min(due, end) - sent, loud ? level(word) : 0);
        sent = Math.min(due, end);
      }
      for (let k = 0; k < 3; k++) {
        const { out } = render();
        out.forEach((v, i) => {
          const steady = v === before; // not the slope between a word and its quiet
          before = v;
          const word = Math.round((v * 32768 - level(0)) / 1100);
          const w = words[word];
          if (!steady || w === undefined || Math.abs(v * 32768 - level(word)) > 2) return;
          w.last = now() - QUANTUM + i;
          if (w.heard++ === 0) w.first = w.last;
        });
      }
    }
    const inMs = (samples: number) => Math.round((samples * 1000) / RATE);
    return words.map((w): Word => ({
      late: inMs(w.first - w.sent),
      broken: inMs(w.last - w.first + 1 - w.heard),
      missing: inMs(WORD * 3 * 0.995 - w.heard),
    }));
  }
  /** A sink in a call just connected. */
  const called = (queueS: number, adaptive = false) => {
    const s = sink(queueS, undefined, adaptive);
    live(s.p, s.render, IN_RATE, 0, seen());
    send(s.p, "talk-on");
    return s;
  };
  const late = (words: Word[], n: number) => words[n]?.late ?? NaN;
  const whole = (words: Word[]) => {
    for (const w of words) {
      expect(w.broken).toBeLessThan(2);
      expect(w.missing).toBeLessThan(2);
    }
  };

  it("is heard a third of a second late at real time, not the queue's length, each word whole", () => {
    for (const [queueS, adaptive, least, most] of [
      [1.5, false, 280, 320],
      [2, false, 280, 320],
      [0.4, false, 280, 320],
      [1.5, true, 40, 80],
      [0, false, 40, 80],
    ] as const) {
      const words = talk(called(queueS, adaptive), 6);
      whole(words);
      for (const w of words.slice(1)) {
        expect(w.late).toBeGreaterThan(least);
        expect(w.late).toBeLessThan(most);
      }
    }
  });

  it("is heard broken by a stall once: it keeps as much from then on, and lets it go after thirty seconds and more", () => {
    const words = talk(called(1.5), 25, 1, [4.8, 14.8], 500);
    expect(words.filter((w) => w.broken >= 2)).toHaveLength(1);
    for (const w of words) expect(w.broken).toBeLessThan(260);
    for (const w of words) expect(w.missing).toBeLessThan(2);
    expect(late(words, 4)).toBeGreaterThan(520);
    expect(late(words, 4)).toBeLessThan(580);
    const once = talk(called(1.5), 25, 1, [4.8], 500);
    expect(late(once, 18)).toBeGreaterThan(520);
    expect(late(once, 24)).toBeLessThan(320);
  });

  it("on a machine under real time waits in the quiets, not in the words, never longer than a second", () => {
    for (const pace of [0.9, 0.8, 0.7]) {
      const words = talk(called(1.5), 20, pace);
      whole(words.slice(4));
      for (const w of words) expect(w.late).toBeLessThan(1000 / pace + 60);
    }
  });

  it("sets itself right in the quiet it is connected in: a stop in the first word is not heard", () => {
    const words = talk(called(1.5), 3, 1, [0.5], 250);
    whole(words);
    expect(late(words, 0)).toBeLessThan(320);
  });

  /** `seconds` of `v` sent at `pace` of real time: the milliseconds of silence played meanwhile. */
  function slow({ p, render }: ReturnType<typeof sink>, seconds: number, v: number, pace: number): number {
    let silent = 0;
    let part = 0;
    for (let q = 0; q < (seconds * RATE) / QUANTUM; q++) {
      part += (pace * QUANTUM * IN_RATE) / RATE;
      if (part >= 128) {
        pcm(p, 128, v);
        part -= 128;
      }
      for (const x of render().out) silent += Math.abs(x) < 0.01 ? 1 : 0;
    }
    return (silent * 1000) / RATE;
  }

  it("holds a tune without a quiet on a machine a little slow: half a second from before it, then as the tune took", () => {
    const s = sink(1.5);
    slow(s, 40, 0, 0.95);
    slow(s, 3, 8000, 0.95); // it rings
    send(s.p, "talk-on");
    slow(s, 0.4, 0, 0.95);
    slow(s, 3, 8000, 0.95); // the quiet before it is heard late
    // half a second of ten is missing: what the call began with holds it
    expect(slow(s, 7, 8000, 0.95)).toBeLessThan(20);
    slow(s, 10, 8000, 0.95);
    slow(s, 1, 0, 0.95);
    slow(s, 5, 8000, 0.95);
    // and again: the stretch before told how much it takes
    expect(slow(s, 13, 8000, 0.95)).toBeLessThan(20);
  });

  it("plays a key's tone at once, the words after it whole, and a tune after the call waits its queue again", () => {
    const s = called(1.5);
    const words = talk(s, 3);
    whole(words);
    // the key in a word: what is queued of it goes, down to the target
    live(s.p, s.render, IN_RATE, 8000, seen());
    send(s.p, "key");
    const pressed = now();
    const tone = seen(0.4);
    live(s.p, s.render, IN_RATE / 10, 16_000, tone);
    expect((tone.sound - pressed) / RATE).toBeLessThan(0.06);
    // also after the phone's silence before it; a longer one is a quiet that waits
    live(s.p, s.render, IN_RATE, 8000, seen());
    for (const [silence, atOnce] of [
      [0.4, true],
      [1, false],
    ] as const) {
      send(s.p, "key");
      live(s.p, s.render, silence * IN_RATE, 0, seen());
      const later = now();
      const second = seen(0.4);
      live(s.p, s.render, IN_RATE, 16_000, second);
      expect((second.sound - later) / RATE < 0.06).toBe(atOnce);
    }
    live(s.p, s.render, 0.4 * IN_RATE, 0, seen());
    const after = talk(s, 5);
    whole(after);
    expect(late(after, 2)).toBeGreaterThan(280);
    expect(late(after, 2)).toBeLessThan(320);
    send(s.p, "talk-off");
    live(s.p, s.render, IN_RATE, 0, seen());
    const at = now();
    const tune = seen();
    live(s.p, s.render, 2 * IN_RATE, 8000, tune);
    expect((tune.sound - at) / RATE).toBeGreaterThan(1.4);
  });

  it("ends as it went on: its last sound whole on a slow machine, and nothing of it stays queued", () => {
    const s = called(1.5);
    talk(s, 6, 0.8);
    slow(s, 0.5, 0, 0.8);
    // two seconds of a last sound, hung up in the middle of it
    slow(s, 1.2, 8000, 0.8);
    send(s.p, "talk-off");
    expect(slow(s, 0.8, 8000, 0.8)).toBeLessThan(2);
    slow(s, 2, 0, 1);
    const said = (s.p.port.posted as Float64Array[]).filter((m) => m[0] === WORKLET_REPORT.counters).at(-1);
    expect(said?.[WORKLET_COUNTER.fill]).toBeLessThan(2 * TARGET);
  });

  it("begins with what was queued before it: a tone's rest goes, the first word stays whole", () => {
    // the tone a caller hears, a second and a half of it queued; a ring, cut short by the key that answers
    for (const before of [[], [[0, "key"]] as [number, string][]]) {
      const s = sink(1.5);
      live(s.p, s.render, IN_RATE, 0, seen());
      live(s.p, s.render, 2 * IN_RATE, 1000, seen());
      live(s.p, s.render, IN_RATE / 4, 0, seen());
      const words = talk(s, 4, 1, [], 0, [...before, [0, "talk-on"]]);
      whole(words);
      expect(late(words, 1)).toBeLessThan(320);
    }
  });

  it("keeps the motor with its sound where a quiet is made longer or shorter", () => {
    for (const waiting of [0, 0.6]) {
      const { p, render } = called(1.5);
      if (waiting > 0) pcm(p, waiting * IN_RATE, 0); // more than the call holds: skipped in the quiet
      live(p, render, IN_RATE, 0, seen());
      send(p, "vibra-on");
      const at = now();
      const s = seen();
      live(p, render, IN_RATE, 8000, s);
      expect(Math.abs(s.motor - s.sound)).toBeLessThanOrEqual(6); // the two samples between which the sink stands
      expect((s.sound - at) / RATE).toBeLessThan(0.32);
    }
  });
});

describe("the sound in shared memory", () => {
  /** A phone's sound played through one sink: what the core says, drawn from `seed`, and the quanta between; `late`:
   *  a message reaches the worklet only that many quanta after it was posted. Everything heard and reported. */
  function played(memory: SharedArrayBuffer | null, seed: number, late: number) {
    wall = 1_000_000;
    quanta = 0;
    let x = seed;
    const draw = (n: number) => {
      x = (Math.imul(x, 1103515245) + 12345) >>> 0;
      return (x >>> 16) % n;
    };
    const p = new Sink({ processorOptions: { motor: MODEL, memory } });
    const page = pagePort(p);
    const way: { at: number; data: unknown }[] = [];
    const arrive = () => {
      while (way[0] !== undefined && way[0].at <= quanta) send(p, way.shift()?.data);
    };
    const core = new CoreSound(memory, (data) => {
      way.push({ at: quanta + late, data });
      arrive();
    });
    const sound: number[] = [];
    const motor: number[] = [];
    const render = (n: number) => {
      for (let k = 0; k < n; k++) {
        arrive();
        scope.currentTime = (quanta * QUANTUM) / RATE;
        const [l, r, speed, level] = [0, 0, 0, 0].map(() => new Float32Array(QUANTUM));
        const out = [
          [l, r],
          [speed, level],
        ] as Float32Array[][];
        const [queue, adaptive] = [seed % 2 === 0 ? 0.4 : 0, seed % 4 < 2 ? 1 : 0];
        p.process([], out, { queue: new Float32Array([queue]), adaptive: new Float32Array([adaptive]) });
        for (const c of [l, r]) sound.push(...(c ?? []));
        motor.push(...(speed ?? []));
        quanta++;
        wall += (QUANTUM * 1000) / RATE;
      }
    };
    let first = 0;
    for (let turn = 0; turn < 900; turn++) {
      // loud, silent, and too low to be loud before the next loud stretch
      const peak = turn % 300 < 200 ? 10_000 : turn % 300 < 280 ? 0 : 120;
      const two = draw(4) === 0;
      const n = 100 + draw(120);
      const pcm = Int16Array.from({ length: two ? 2 * n : n }, () => draw(2 * peak + 1) - peak);
      core.sound(pcmMessage(pcm, first, IN_RATE, two ? 2 : 1));
      first += n;
      const said = draw(40);
      if (said === 0) core.say("key");
      if (said === 1) core.say("vibra-on");
      if (said === 2) core.say("vibra-off");
      if (said === 3 && draw(4) === 0) core.say("flush");
      if (said === 4) core.say("queue"); // a sound begins
      // a slice's output, now and then a stretch with none and the burst after it
      const slow = turn % 211;
      if (slow < 200) render(draw(3) + 2);
      if (slow === 210) render(30);
    }
    render(2000);
    return { core, sound, motor, page: page.posted, port: p.port.posted };
  }

  for (const late of [0, 1, 7]) {
    it(`is heard and reported as the same sound posted, its messages ${late} quanta on their way`, () => {
      for (const seed of [2, 3, 4, 5]) {
        const shared = played(soundMemory(), seed, late);
        const heardShared = [shared.sound, shared.motor, shared.page, shared.port];
        // with nothing on its way the worklet has all of either at the same quantum, so they are the same to the sample
        const posted = played(null, seed, 0);
        if (late === 0) expect(heardShared).toEqual([posted.sound, posted.motor, posted.page, posted.port]);
        const loud = (v: number[]) => v.filter((s) => Math.abs(s) > 0.01).length;
        expect(loud(shared.sound)).toBeGreaterThan(0.97 * loud(posted.sound));
        expect(shared.core.written).toBe(900);
        // all the sound taken, each piece once
        const received = (port: unknown[]) =>
          (port as Float64Array[]).filter((m) => m[0] === WORKLET_REPORT.counters).at(-1)?.[WORKLET_COUNTER.received];
        expect(received(shared.port)).toBe(received(posted.port));
      }
    });
  }

  it("is read where the context stands still, by the message that found no room", () => {
    const memory = soundMemory();
    const p = new Sink({ processorOptions: { motor: MODEL, memory } });
    const core = new CoreSound(memory, (data) => {
      send(p, data);
    });
    for (let i = 0; i < 1000; i++) core.sound(pcmMessage(new Int16Array(160).fill(8000), 160 * i));
    expect(core.written + core.posted).toBe(1000);
    expect(core.posted).toBeLessThan(17);
    // what waits is the newest target's worth: the usual delay, once it renders
    const out = () => {
      const o = [[new Float32Array(QUANTUM)], [new Float32Array(QUANTUM), new Float32Array(QUANTUM)]];
      p.process([], o, {});
      return o[0]?.[0] ?? new Float32Array(0);
    };
    expect(Math.abs(out()[5] ?? 0)).toBeGreaterThan(0.2);
  });

  it("comes on the port where the worklet has no memory", () => {
    const p = new Sink({ processorOptions: { motor: MODEL, memory: new ArrayBuffer(8) } });
    const memory = soundMemory();
    const core = new CoreSound(memory, (data) => {
      send(p, data);
    });
    for (let i = 0; i < 20; i++) core.sound(pcmMessage(new Int16Array(160), 160 * i));
    expect([core.written, core.posted]).toEqual([0, 20]);
  });
});
