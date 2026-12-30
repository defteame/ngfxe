// SPDX-License-Identifier: MPL-2.0
// The PCM sink. The core owns this processor's port (the page transferred the node's end to it) and gives it 16 kHz PCM
// chunks (./pcm.ts), in shared memory where the page has it (./sound-share.ts), else on the port, so sound never crosses
// the page's main thread. The processor resamples to the context's rate
// by linear interpolation, the ratio steered by at most ±0.5 % toward the target fill (a twin of
// src/emulator/libs/app/ngfxe-app-driver/src/native/resample.rs), and reports its counters on the same port every
// quarter second.
//
// A chunk is one channel, or two (left first) while the phone plays in stereo. The ring holds the two's mean, which is
// the sound of one channel, and beside it half their difference, and the output is always left and right.
//
// The target fill is 50 ms in a 4.1 s ring (./audio-ring.ts). After a stall the fill is resynchronised, not steered:
// past twice the target (the burst after a stall) it is trimmed to the target, counted apart from overflow. The core
// sends "flush" on a pause, a restore and the end of full speed: the ring empties and nothing counts as an underrun
// until it is primed again. While the context does not render (suspended until the person's first click) and after a
// gap in rendering, only the newest target's worth is kept: stale sound is latency.
//
// The gaps a listener hears are logged: each run dry from its first silent sample until the ring is primed again,
// each resync's trim, and each stop of the worklet's own rendering past 100 ms. They go out as
// `[WORKLET_REPORT.gaps, (start ms, length µs, kind)…]` with the counters, on Date.now()'s clock (kinds: `GAP_KINDS`).
//
// The queue: the page's setting, this node's `queue` parameter in seconds (0 off, 0.4, 0.8, 1.5, 2; 1.5 by default,
// kept per browser). A sound that starts after 300 ms of silence, with only silence queued and no key in the last
// 300 ms of wall time or incoming sound (a key's own sound plays at once), waits until that much of it is queued: a later
// start nobody hears buys a cushion against the machine's slow stretches. The ring then holds that much (its goal),
// silences included, so a rest keeps its length and the next sound has its cushion at once. The goal falls back to
// the target when the cushion is spent (a run dry re-primes at the target, so no gap is longer than without a queue)
// and at a key (the queue is cut back to the target, so the key's sound, or the melody or ring it stops, is heard at
// once; logged as a trim; a run may set a floor, the node's `floor` parameter, kept at a key instead of the target).
// The desktop's ring does the same (src/emulator/libs/app/ngfxe-app-driver/src/native/audio.rs).
// Also logged: each queued sound's wait (kind 13) and each key's sound played at once (kind 14).
//
// The cushion goes once the machine keeps up: for 10 s no run dry, resync's trim or stall, and a held cushion's fill
// within 75 % to 125 % of its goal (lower, the machine fell behind; higher, it is catching up: a pacing debt paid
// back); a key's cut is the person's, not the machine's. Then a silence past its first second (shorter rests keep
// their length) is not kept while the ring holds more than its target. While it is let go the goal follows the fill
// down as it plays, never under the target (a jump would trim the sound still queued before the silence); a loud
// sample ends it, leaving the cushion where it was. The sound after the silence is back in step with the picture, and
// no sound after a silence queues again (it plays at once) until the machine stops keeping up, which arms the queue
// again. Ten seconds: a row with a slow second every few (a camera's photos) keeps its cushion. Counted with the
// samples flushed. Adaptive (the node's `adaptive` parameter): calm from the start and after a pause or a restore, so
// the sound plays at once, in step, until the first run dry, trim or stall arms the queue (that gap is heard once).
//
// What stays queued after a run dry (`sound_ring::Cover`'s twin): a machine a little too slow for a phone's music stops
// for a tenth of a second again and again and makes the lost time up each time, and trimmed to the target that sound
// was lost, so the next stop found the ring as low. So after a run dry inside a sound the fill aimed at is the target
// and as much again as the longest stop heard: the next one like it isn't heard. Nothing waits for it (the ring is
// primed at the target as ever, only what the machine makes up then stays), and it is at most the queue's length with
// the target (none with the queue off). It goes with the next sound after a silence, which has the queue, at a key, at
// a flush, and by 0.4 % of the sound played once 10 s passed in which the ring would not have run dry without it. A
// sound that runs dry a second time within 5 s goes on once 200 ms are queued, not 50 (at most the queue's length): a
// machine that goes on stopping is heard as a few stops, not as many, with no more silence in all. Not within a key's
// interval, whose tone would wait. No cover in a call, which has rules of its own (below) until what it left is played.
//
// A sound may begin faint: after a silence its first sample above a lower mark (`FAINT`) is the onset of one that would
// queue, so its beginning waits with the rest and it is heard in one piece. Not in the 300 ms after a key, where the
// first loud sample is the key's own sound; and such a sound, with nothing loud in it yet, is no silence to be let go.
//
// The core's "queue" says that a sound begins with what it sends next: that is the onset, calm or not, so what is faint
// in its beginning waits with the rest. A phone started as fast as the machine can (ngfxe-app-driver's driver/start.rs)
// sends none of its silence, so the ring wouldn't run dry before a tune the machine then plays too slowly.
//
// A node put in place of another (the page made its context again: the old one stood still, or its device went) goes on
// from that one's ring where the machine keeps up: the core's first message says how it stands (`WORKLET_CARRY`), its
// next brings the sound still to play, so the sound is heard at once, with the cushion it had and no further behind the
// picture. Where the machine hasn't kept up the core says nothing: the sound queues as after a silence.
//
// A soft place in a sound that goes on (music at a low volume, a call's hum: samples too low to be loud, but not 0) is
// heard, and a wait in it too, so it is no silence: the sound plays on, and from there in step (calm, as above) where the
// machine kept up for 10 s. Only if the machine fell behind lately, three run drys in 10 s or a held cushion short by
// more than the target, does a soft place count as a silence: its wait saves more run drys than it costs.
//
// A call ("talk-on" to "talk-off", the core's word) has rules of its own (`CALL_RING`, every host's): a queue as long
// as a tune's would keep every word of it that late. The ring aims at as much as the machine fell behind lately from
// one quiet to the next (30 s without one count as one), the most of the last 30 to 40 s, at least 300 ms and at most a
// second and the queue chosen (none with the queue off). For the call's first 10 s the half minute before it counts
// too, up to half a second: nobody knows yet how long the other side goes on for without a quiet. What was queued
// before the call past that goes. In a quiet, once 200 ms of it played (the one the call is connected in counts), what
// is past the goal is skipped, and play waits where the ring falls short. Run dry, it plays on from the target, and as
// above from 200 ms the second time. A key cuts the queue as ever, and until its tone has begun, the first sound after
// a quiet, or a second has played, no quiet under 600 ms waits: a phone is silent for a third of a second before the
// tone. A key let go is not said in a call. Else talk is dropped only where more than a second past the queue lies in
// the ring. Over, the call keeps these rules until what it left is played.
//
// A "vibra-on" counts as a loud sample (`loud`). After 300 ms of silence it is the onset and queues like sound, so the
// sound after it keeps the machine's spacing however late it reaches the sink. Otherwise it restarts the 300 ms quiet
// count, so no later onset leaves it behind. A start with no sound after it waits the queue too.
//
// The vibra in the sound (./motor.ts): the core's states are placed in the ring where the sound before them ends and
// taken where it plays, or at once where the ring lets it go unplayed (a trim, a key's cut, a flush, a drop before
// rendering); states sent in the silence an onset drops are kept ahead of the sound (up to the queue's worth). The
// motor's speed and the buzz's envelope go sample by sample on the node's second output (two channels, when the page
// gave the motor's model), and each heard state goes to the page's own port.

import { AUDIO_QUEUE_MAX_MS, CAPACITY, IN_RATE, TARGET } from "./audio-ring.ts";
import {
  CALL_RING,
  GAP_KINDS,
  SOUND_RING,
  WORKLET_CARRY,
  WORKLET_COUNTER,
  WORKLET_REPORT,
} from "./generated/protocol.ts";
import { AHEAD, isPagePort, Motor, motorModelOf, vibraCode, VibraMarks, vibraOf, type VibraState } from "./motor.ts";
import { PCM_HEADER } from "./pcm.ts";
import { type SoundReader, soundReader, type TakesPcm } from "./sound-share.ts";

// The AudioWorkletGlobalScope's own names (this module runs there, not in a window).
declare const sampleRate: number;
declare const currentTime: number;
declare abstract class AudioWorkletProcessor {
  readonly port: MessagePort;
  constructor(options?: { processorOptions?: unknown });
  abstract process(
    inputs: Float32Array[][],
    outputs: Float32Array[][],
    parameters: Record<string, Float32Array>,
  ): boolean;
}
declare function registerProcessor(name: string, ctor: new () => AudioWorkletProcessor): void;
/** A parameter a processor declares (the Web Audio API's `AudioParamDescriptor`, not in this scope's types). */
interface ParamDescriptor {
  name: string;
  defaultValue: number;
  minValue: number;
  maxValue: number;
  automationRate: "a-rate" | "k-rate";
}

/** The processor's name; audio.ts repeats it (it cannot import this module, which only a worklet can run). */
const WORKLET_NAME = "ngfxe-pcm";

// A sample this high is loud (-42 dBFS: a lone sample of 65 during a call's setup held off the onset after it), one under
// it no silence once so many of them were other than 0 (20 ms); the quiet that makes a loud sample an onset (300 ms of
// input); and no onset this soon after a key. Every host's rules (`SOUND_RING`).
const QUIET = SOUND_RING.quiet / 32768;
const SOFT = SOUND_RING.soft;
// a sound's faint beginning is above this (module head)
const FAINT = SOUND_RING.faint / 32768;
const ONSET_QUIET = SOUND_RING.onset_quiet;
const KEY_HOLDOFF_MS = SOUND_RING.key_holdoff_ms;
const KEY_HOLDOFF_SAMPLES = (KEY_HOLDOFF_MS * IN_RATE) / 1000;
// what a key leaves queued of a held cushion by default (the target: the key's sound at once), seconds
const KEY_FLOOR_S = SOUND_RING.key_floor_ms / 1000;
// the cushion's drain (module head): the machine kept up this long, and the silence kept whole before it starts
const DRAIN_CALM_MS = SOUND_RING.drain_calm_ms;
const DRAIN_SILENCE = SOUND_RING.drain_silence;
const STEADY_LOW = SOUND_RING.steady_low_pct / 100;
const STEADY_HIGH = SOUND_RING.steady_high_pct / 100;
// run dry this often in the drain's 10 s, the machine fell behind lately (module head)
const BEHIND_DRIES = SOUND_RING.behind_dries;
// how fast the cover goes once it isn't needed (module head)
const COVER_EASE = SOUND_RING.cover_ease_ppm / 1e6;
// a sound that ran dry twice within so long waits for this much (module head)
const AGAIN = (SOUND_RING.again_ms * IN_RATE) / 1000;
const AGAIN_WITHIN_MS = SOUND_RING.again_within_ms;
// a call's rules (module head), samples
const CALL_LEAST = (CALL_RING.least_ms * IN_RATE) / 1000;
const CALL_MOST = (CALL_RING.most_ms * IN_RATE) / 1000;
const CALL_BEFORE = (CALL_RING.before_ms * IN_RATE) / 1000;
const CALL_LATE = (CALL_RING.late_ms * IN_RATE) / 1000;
const MAX_STEER = 0.005;
const GAIN = 0.01;
const SMOOTHING = 0.05;

class NgfxePcm extends AudioWorkletProcessor {
  private readonly ring = new Float32Array(CAPACITY); // the mean of the channels
  private readonly sides = new Float32Array(CAPACITY); // half the left less the right, at the same places
  private head = 0;
  private count = 0;
  private readonly step = IN_RATE / sampleRate;
  private pos = 0;
  private cur = 0;
  private next = 0;
  private curSide = 0;
  private nextSide = 0;
  private side = 0; // the half difference of the sample `pop` gave last
  private fillAvg = 0;
  private steer = 0;
  private primed = false;
  private underrunEvents = 0;
  private underrunSamples = 0;
  private overflow = 0;
  private received = 0;
  private flushed = 0;
  private trims = 0;
  private trimmed = 0;
  private quanta = 0;
  private lastRender = 0; // Date.now() of the last render quantum; 0: not rendering yet
  private gapStart = 0; // Date.now() at the first silent sample of a run dry not yet over; 0: none
  private gapSamples = 0; // its output samples of silence so far
  private gaps: number[] = []; // [start ms, length µs, kind] … not yet posted
  private queue = 0; // samples; 0: off (the node's `queue` parameter)
  private floor = TARGET; // samples: what a key leaves queued of a held cushion (the node's `floor` parameter)
  private adaptive = false; // the node's `adaptive` parameter: calm (in step) from the start and after a flush
  private goal = TARGET; // the fill the ring primes to and steers toward: TARGET, or a queued sound's
  private cover = 0; // samples past the target that stay queued after a run dry (module head); 0 while a queue is held
  private spareFrom = 0; // Date.now() since when the cover wasn't needed
  private dryAt = -Infinity; // Date.now() of the last run dry
  private again = 0; // the fill a sound run dry again waits for (module head); 0: the goal alone
  private sinceLoud = 1 << 30; // input samples since the last loud one
  private soft = 0; // the input samples other than 0, less those that were 0, up to twice `SOFT`
  private silent = 0; // input samples since the last one heard, loud or in soft music (`hears`)
  private rested = true; // a silence of 300 ms came since the last loud sample
  private faint = false; // a sound began with a faint sample or the core's word, and nothing in it was loud yet
  // Date.now() of the last run drys, the oldest first
  private readonly dries: number[] = Array<number>(BEHIND_DRIES).fill(-Infinity);
  private keyLeft = 0; // samples left in the key interval, including any silence the sink lets go
  private keyAt = 0; // Date.now() of the last key the core said
  private onsets = 0;
  private onsetAt = 0; // Date.now() of a queued onset not playing yet; 0: none
  private steadyFrom = Date.now(); // since when the machine has kept up: the last run dry, resync's trim, stall, flush
  private calm = false; // the cushion let go in a long silence: no onset queues until the machine stops keeping up
  private draining = false; // a silence's rest let go now: the goal follows the fill down (a loud sample ends it)
  private connected = false; // a call is, by the core's word
  private talk = false; // a call's rules hold (module head)
  private still = 0; // a call's samples played since the last loud one
  private low = 0; // those of them that were not 0
  private due = 0; // a call's key was pressed, and its tone hasn't begun: samples it is still waited for
  // How far the machine fell behind (module head): since when it owes its sound (0: no sound yet, or none since a flush),
  // the least samples it owed in this stretch, when the stretch and the turn began, and the most past that least in this
  // turn and those before it
  private owedFrom = 0;
  private owedLeast = 0;
  private stretchAt = 0;
  private turnAt = 0;
  private readonly fell = Array<number>(CALL_RING.turns + 1).fill(0);
  private readonly reportEvery = Math.max(1, Math.round((sampleRate * 0.25) / 128));
  // the vibra in the sound (module head): its marks, the motor where the page gave its model, the page's port, and the
  // states taken for the next quantum: [output sample, 1 on | 0 off]…
  private readonly marks = new VibraMarks();
  private readonly motor: Motor | null;
  private page: MessagePort | null = null;
  private saidOns = 0; // the queued on count last sent to the page (./motor.ts)
  private readonly shared: SoundReader | null; // the core's sound in shared memory, where the page has it
  private readonly changes: number[] = [];

  /** The page's setting (module head): the sound queued before it plays, seconds. */
  static get parameterDescriptors(): ParamDescriptor[] {
    return [
      { name: "queue", defaultValue: 0, minValue: 0, maxValue: AUDIO_QUEUE_MAX_MS / 1000, automationRate: "k-rate" },
      {
        name: "floor",
        defaultValue: KEY_FLOOR_S,
        minValue: 0,
        maxValue: AUDIO_QUEUE_MAX_MS / 1000,
        automationRate: "k-rate",
      },
      { name: "adaptive", defaultValue: 0, minValue: 0, maxValue: 1, automationRate: "k-rate" },
    ];
  }

  constructor(options?: { processorOptions?: unknown }) {
    super(options);
    const given = options?.processorOptions as { motor?: unknown; memory?: unknown } | undefined;
    const model = motorModelOf(given?.motor);
    this.motor = model ? new Motor(model, sampleRate) : null;
    this.shared = soundReader(given?.memory);
    this.port.onmessage = (event: MessageEvent) => {
      this.shared?.drain(this.store); // the sound sent before this message
      if (event.ports.length > 0) {
        this.takePort(event.data, event.ports); // the page's, not the core's
        return;
      }
      const vibra = vibraOf(event.data);
      if (event.data === "flush") {
        this.flush();
      } else if (event.data === "talk-on" || event.data === "talk-off") {
        this.connected = event.data === "talk-on";
        this.call();
      } else if (event.data === "key") {
        this.keyAt = Date.now();
        this.keyLeft = KEY_HOLDOFF_SAMPLES;
        this.cutQueue();
        this.due = this.talk ? CALL_RING.tone_within : 0;
        this.still = this.low = 0; // a quiet begins anew
      } else if (event.data === "queue") {
        // a sound's start (module head), whatever was heard before it
        this.calm = false;
        this.rested = true;
        this.sinceLoud = Math.max(ONSET_QUIET, this.count);
        this.loud();
        this.faint = true;
      } else if (vibra !== undefined) {
        // placed where the sound before it ends; an on is also a sound's start (module head: placed first, so an onset
        // keeps it); taken at once if all that sound has gone
        this.marks.place(vibra);
        if (vibra === true) this.loud();
        this.take(this.marks.pass(), 0);
      } else if (event.data instanceof Float64Array) {
        this.carry(event.data);
      } else {
        this.push(event.data);
      }
      this.shared?.took();
    };
  }

  // The ring this node goes on from, one that kept up (module head); the sound still to play comes next.
  private carry(ring: Float64Array): void {
    this.goal = Math.min(CAPACITY, Math.max(TARGET, ring[WORKLET_CARRY.goal] ?? 0));
    this.sinceLoud = ring[WORKLET_CARRY.since_loud] ?? 0;
    this.calm = ring[WORKLET_CARRY.calm] === 1;
    this.adaptive = ring[WORKLET_CARRY.adaptive] === 1;
    this.rested = ring[WORKLET_CARRY.rested] === 1;
    this.steadyFrom = Date.now() - DRAIN_CALM_MS;
  }

  // A call's rules (module head): from where it is connected, the queue on, until what it left is played.
  private call(): void {
    const on = this.connected && this.queue > 0;
    if (on && !this.talk) {
      this.talk = true;
      this.due = 0; // the key that answered has none
      this.connects(Date.now());
      this.still = Math.max(0, this.sinceLoud - this.count); // a quiet it is connected in
      this.low = 0;
      this.onsetAt = 0;
      this.draining = false;
      this.cover = this.again = 0;
      this.goal = this.talkGoal();
      this.keepNewest(this.goal, false);
    } else if (!on && this.talk && this.sinceLoud >= this.count) {
      this.talk = false;
      this.keepNewest(TARGET, false);
      this.goal = TARGET;
    }
  }

  // What the call's ring aims at: as much as the machine fell behind lately, within the call's least and the queue.
  private talkGoal(): number {
    const most = Math.min(this.queue, CALL_MOST);
    const least = this.adaptive ? TARGET : Math.max(TARGET, Math.min(CALL_LEAST, most));
    return Math.max(least, Math.min(most, Math.round(Math.max(...this.fell)) + TARGET));
  }

  // The samples the machine owes at `now`, and from them how far it fell behind.
  private measure(now: number): void {
    if (this.owedFrom === 0) return;
    // rendering stood still: what came meanwhile may still wait on the port
    if (this.lastRender !== 0 && now - this.lastRender > 100) this.owedFrom += now - this.lastRender;
    const owed = this.owes(now);
    this.owedLeast = Math.min(this.owedLeast, owed);
    this.fell[0] = Math.max(this.fell[0] ?? 0, owed - this.owedLeast);
    if ((this.talk && this.quiet()) || now - this.stretchAt >= CALL_RING.stretch_ms) {
      this.stretchAt = now;
      this.owedLeast = owed;
    }
    if (now - this.turnAt >= CALL_RING.turn_ms) {
      this.turnAt = now;
      this.fell.pop();
      this.fell.unshift(0);
    }
  }

  private owes(now: number): number {
    return ((now - this.owedFrom) * IN_RATE) / 1000 - this.received;
  }

  // A call begins: the most the machine fell behind before it counts for one more turn, within `CALL_BEFORE`.
  private connects(now: number): void {
    const before = Math.min(CALL_BEFORE, Math.max(...this.fell));
    this.fell.fill(0);
    this.fell[CALL_RING.turns] = before;
    this.turnAt = this.stretchAt = now;
    if (this.owedFrom !== 0) this.owedLeast = this.owes(now);
  }

  // Whether what a call played last ends in a quiet.
  private quiet(): boolean {
    return this.still >= (this.due > 0 ? CALL_RING.before_tone : CALL_RING.still) && this.low < CALL_RING.low;
  }

  // Before a call's quantum: in a quiet, what is queued past the goal is skipped, and where the ring falls short of it
  // play waits.
  private talks(): void {
    const goal = this.talkGoal();
    if (this.primed) this.goal = goal;
    if (!this.quiet()) return;
    let past = 0;
    while (this.count - past > goal && this.level(past) < QUIET) past++;
    if (past > 0) this.keepNewest(this.count - past, false);
    if (this.count < goal - TARGET) {
      this.primed = false;
      this.goal = goal;
    }
  }

  // The magnitude of the `n`th sample still to play, of two channels the larger.
  private level(n: number): number {
    const at = (this.head + n) % CAPACITY;
    return Math.abs(this.ring[at] ?? 0) + Math.abs(this.sides[at] ?? 0);
  }

  // The page's own port: the first the page's message carries (module head); a later one, or one that comes otherwise,
  // is closed unheard. Once taken, it hears the current state, if one is carried.
  private takePort(data: unknown, ports: readonly MessagePort[]): void {
    const page = ports[0];
    if (this.page !== null || !isPagePort(data, ports) || page === undefined) {
      for (const p of ports) p.close();
      return;
    }
    this.page = page;
    if (this.marks.heard !== null) page.postMessage([vibraCode(this.marks.heard), currentTime]);
    if (this.marks.ons > 0) page.postMessage([AHEAD, currentTime, this.marks.ons]);
  }

  // A taken state (`VibraMarks.pass`: undefined if none changed) at output sample `i` of the next quantum (0: between
  // quanta): the motor follows it from there and the page hears it at that sample's time, with the queued on count if
  // that changed.
  private take(state: VibraState | undefined, i: number): void {
    const t = currentTime + i / sampleRate;
    if (state !== undefined) {
      this.changes.push(i, state === true ? 1 : 0);
      this.page?.postMessage([vibraCode(state), t]);
    }
    this.sayOns(t);
  }

  // Sends the queued on count (./motor.ts) to the page at `t` if it changed: a placed on at once (so the page readies
  // what follows the motor before its sound plays), a taken one with its state.
  private sayOns(t: number): void {
    const ons = this.marks.ons;
    if (ons === this.saidOns) return;
    this.saidOns = ons;
    this.page?.postMessage([AHEAD, t, ons]);
  }

  // `n` samples dropped unplayed (a flush, trim, cut or drop): their states are taken at once.
  private letGo(n: number): void {
    this.take(this.marks.pass(n), 0);
  }

  // The fill aimed at while the ring plays, whole samples: the goal and the cover.
  private aim(): number {
    return this.goal + Math.floor(this.cover);
  }

  // The machine stopped keeping up (a run dry, a resync's trim, a stall, a flush): the queue armed again.
  private unsteady(): void {
    this.steadyFrom = Date.now();
    this.calm = false;
  }

  // The machine fell behind lately (module head).
  private behind(now: number): boolean {
    return now - (this.dries[0] ?? -Infinity) < DRAIN_CALM_MS;
  }

  private flush(): void {
    this.unsteady();
    this.owedFrom = 0; // the machine owes nothing for a pause
    this.fell.fill(0);
    this.calm = this.adaptive; // adaptive: in step again after a pause or a restore, until a slowdown arms the queue
    this.closeGap(); // a pause or a restore ends the silence a listener heard as a gap
    this.letGo(this.count);
    this.flushed += this.count;
    this.head = 0;
    this.count = 0;
    this.primed = false;
    this.goal = TARGET;
    this.cover = this.again = 0;
    this.onsetAt = 0;
    this.keyLeft = 0;
    this.faint = false;
  }

  // A key while a queued sound waits (module head): the queue is cut back to the target (or a run's floor, the node's
  // `floor` parameter: that much kept, the key's sound that much later), so the key's own sound, or the sound it
  // stops, is heard at once; logged as a trim (kind 2).
  private cutQueue(): void {
    // what a sound run dry again waits for is cut too
    const held = Math.max(this.aim(), this.again);
    this.again = 0;
    if (held > TARGET) {
      // the floor's worth kept (the target unless a run set more), never more than the cushion held
      const keep = Math.min(held, Math.max(TARGET, this.floor));
      this.keepNewest(keep, true);
      this.goal = Math.min(this.goal, keep);
      this.cover = Math.min(this.cover, keep - this.goal);
      this.fillAvg = keep;
    }
  }

  // A sound's start: a loud sample about to be stored, a vibra-on just placed or the core's word (module head). After
  // 300 ms of silence, with only silence queued, the queue on, the ring at its target and both key intervals over, it is
  // the onset: the queued silence is dropped (except around states sent in it: below), playing resumes once the queue's
  // samples are in, and the wait is logged (kind 13); a key's own sound, never queued, is logged too (kind 14). Either
  // way the quiet count restarts here.
  private loud(offset = 0): void {
    if (this.queues()) {
      const now = Date.now();
      if (this.keyed(now, offset)) {
        this.logGap(now, 0, GAP_KINDS.key_at_once);
      } else if (!this.rested && !this.behind(now)) {
        // a soft place in a sound that goes on: it plays on, in step where the machine kept up
        this.calm = now - this.steadyFrom >= DRAIN_CALM_MS;
      } else {
        // an open run dry was silence (nothing loud for 300 ms): nobody heard it, and the queue starts here
        this.gapStart = 0;
        this.gapSamples = 0;
        // states sent in that silence belong just ahead of the queued sound: only the silence before the first is
        // dropped, the rest kept and played as the machine timed it, at most the queue's worth (./motor.ts)
        const goal = Math.max(TARGET, this.queue);
        const drop = this.marks.onset(this.count, goal);
        this.flushed += drop;
        this.head = (this.head + drop) % CAPACITY;
        this.count -= drop;
        this.primed = false;
        this.goal = goal;
        this.cover = this.again = 0;
        this.onsets++;
        this.onsetAt = now;
      }
    }
    this.sinceLoud = 0;
    this.rested = false;
    this.faint = false;
    this.draining = false; // a sound ends a silence being let go (module head)
  }

  // Whether a loud sample now is an onset, but for a key's own sound and a soft place (`loud`).
  private queues(): boolean {
    return (
      this.queue > 0 &&
      !this.talk &&
      !this.calm &&
      this.goal === TARGET &&
      this.sinceLoud >= ONSET_QUIET &&
      this.sinceLoud >= this.count
    );
  }

  // Whether the sample at `offset` of a chunk come in at `now` is a key's own sound.
  private keyed(now: number, offset: number): boolean {
    return now - this.keyAt <= KEY_HOLDOFF_MS || offset < this.keyLeft;
  }

  // Whether the next input sample is heard, `level` its magnitude, of two channels the larger (the twin of
  // `sound_ring::Hearing`).
  private hears(level: number): boolean {
    this.soft = level === 0 ? Math.max(0, this.soft - 1) : Math.min(2 * SOFT, this.soft + 1);
    return level >= QUIET || (level > 0 && this.soft >= SOFT);
  }

  private push(buffer: unknown): void {
    if (!(buffer instanceof ArrayBuffer) || buffer.byteLength < PCM_HEADER) {
      return;
    }
    const pcm = new Int16Array(buffer);
    this.store(pcm, PCM_HEADER / 2, pcm.length, new Uint8Array(buffer)[1] === 2); // the header's channels (./pcm.ts)
  }

  // The samples of a PCM message into the ring.
  private readonly store: TakesPcm = (pcm, from, to, two) => {
    const n = two ? (to - from) >> 1 : to - from;
    // the cushion's drain (module head): a queued sound's cushion held, the machine keeping up
    const steady = this.goal > TARGET && Date.now() - this.steadyFrom >= DRAIN_CALM_MS;
    for (let i = 0; i < n; i++) {
      const l = (pcm[from + (two ? 2 * i : i)] ?? 0) / 32768;
      const r = two ? (pcm[from + 2 * i + 1] ?? 0) / 32768 : l;
      const level = Math.max(Math.abs(l), Math.abs(r));
      if (this.hears(level)) {
        this.silent = 0;
      } else if (++this.silent >= ONSET_QUIET) {
        this.rested = true;
      }
      if (level >= QUIET) {
        this.loud(i);
      } else if (level > FAINT && this.rested && this.queues() && !this.keyed(Date.now(), i)) {
        // a sound that begins faint (module head)
        this.loud(i);
        this.faint = true;
      } else {
        this.sinceLoud++;
        const quiet = this.faint ? Math.min(this.silent, this.sinceLoud) : this.sinceLoud;
        if (!this.talk && quiet >= DRAIN_SILENCE && this.count > TARGET && (this.calm || steady)) {
          this.calm = true;
          this.draining = true;
          this.flushed++;
          continue;
        }
      }
      if (this.count === CAPACITY) {
        this.overflow++;
        continue;
      }
      const at = (this.head + this.count) % CAPACITY;
      this.ring[at] = (l + r) / 2;
      this.sides[at] = (l - r) / 2;
      this.count++;
      this.marks.written++;
    }
    this.keyLeft = Math.max(0, this.keyLeft - n);
    if (this.owedFrom === 0) {
      this.turnAt = this.stretchAt = Date.now();
      this.owedFrom = this.turnAt - (this.received * 1000) / IN_RATE;
      this.owedLeast = 0;
    }
    this.received += n;
    if (this.lastRender === 0) {
      // not rendering yet (suspended until a click): only the newest samples, the target's worth or a carried ring's goal
      this.keepNewest(this.goal, false);
    }
  };

  // Drops all but the newest `keep` samples: stale sound is latency. A resync (after a burst) counts apart from a flush
  // (before rendering, after a gap).
  private keepNewest(keep: number, resync: boolean): void {
    if (this.count > keep) {
      const drop = this.count - keep;
      this.letGo(drop);
      this.head = (this.head + drop) % CAPACITY;
      this.count = keep;
      if (resync) {
        this.trims++;
        this.trimmed += drop;
        this.logGap(Date.now(), (drop * 1e6) / IN_RATE, GAP_KINDS.trim);
      } else {
        this.flushed += drop;
      }
    }
  }

  private pop(): number | undefined {
    if (this.count === 0) {
      return undefined;
    }
    const v = this.ring[this.head];
    this.side = this.sides[this.head] ?? 0;
    this.head = (this.head + 1) % CAPACITY;
    this.count--;
    this.marks.read++;
    if (this.talk) {
      const level = Math.abs(v ?? 0) + Math.abs(this.side);
      this.due = level >= QUIET && this.still >= CALL_RING.still ? 0 : Math.max(0, this.due - 1);
      this.still = level < QUIET ? this.still + 1 : 0;
      this.low = this.still === 0 ? 0 : level > 0 ? this.low + 1 : this.low;
    }
    return v;
  }

  process(_inputs: Float32Array[][], outputs: Float32Array[][], parameters: Record<string, Float32Array>): boolean {
    this.shared?.drain(this.store);
    this.queue = Math.round((parameters.queue?.[0] ?? 0) * IN_RATE);
    this.floor = Math.round((parameters.floor?.[0] ?? KEY_FLOOR_S) * IN_RATE);
    const adaptive = (parameters.adaptive?.[0] ?? 0) >= 0.5;
    if (adaptive !== this.adaptive) {
      // switched on: calm, in step with the picture, until a slowdown arms the queue; off: the queue as set
      this.adaptive = adaptive;
      this.calm = adaptive;
    }
    const out = outputs[0]?.[0];
    if (!out) {
      return true;
    }
    const right = outputs[0]?.[1]; // the node gives two (./audio.ts); with one channel it is the mean
    const now = Date.now();
    if (this.lastRender !== 0 && now - this.lastRender > 100 && this.primed) {
      this.logGap(this.lastRender, (now - this.lastRender) * 1000, GAP_KINDS.stalled); // the worklet's rendering stopped
    }
    this.measure(now);
    this.call();
    if (this.talk) this.talks();
    if (this.lastRender === 0 || (now - this.lastRender > 100 && !this.talk)) {
      const heard = this.lastRender !== 0 && this.primed;
      this.keepNewest(this.aim(), false); // what is queued past the goal is latency, not sound
      this.primed = false;
      if (heard && this.count < this.goal) this.goal = TARGET; // the cushion spent: primed again at the target
      if (heard) this.unsteady();
      if (heard && this.count < TARGET && this.gapStart === 0) {
        this.gapStart = now; // the re-priming's silence after the stop is heard too
        this.gapSamples = 0;
      }
    }
    this.lastRender = now;
    // the cushion let go: while a silence's rest is let go, the goal follows the fill down as it plays (module head)
    if (this.draining && this.goal > TARGET) this.goal = Math.min(this.goal, Math.max(TARGET, this.count));
    if (this.draining) this.cover = Math.min(this.cover, Math.max(0, this.count - TARGET));
    // a held cushion this short would have run dry at the target: the machine fell behind (module head)
    const held = this.goal > TARGET && this.primed && !this.draining && !this.talk;
    if (held && this.count < this.goal - TARGET) this.dries.fill(now);
    // a held cushion's fill out of its band: the machine fell behind, or is catching up (module head)
    if (held && (this.count < this.goal * STEADY_LOW || this.count > this.goal * STEADY_HIGH)) this.unsteady();
    // the cover goes once the ring would not have run dry without it for 10 s (module head)
    if (this.primed && this.cover > 0) {
      if (this.count < this.cover) this.spareFrom = now;
      else if (now - this.spareFrom >= DRAIN_CALM_MS)
        this.cover = Math.max(0, this.cover - out.length * this.step * COVER_EASE);
    }
    if (this.primed && this.count > (this.talk ? this.queue + CALL_LATE : 2 * this.aim())) {
      this.keepNewest(this.aim(), true); // the burst after a stall: resynchronised, not steered
      this.fillAvg = this.aim();
      this.unsteady();
    }
    const fill = this.count;
    if (!this.primed) {
      if (fill < Math.max(this.goal, this.again)) {
        out.fill(0);
        right?.fill(0);
        if (this.gapStart !== 0) this.gapSamples += out.length;
        this.renderMotor(outputs[1]);
        this.report(fill);
        return true;
      }
      if (this.gapStart !== 0 && !this.rested && !this.talk) {
        // a run dry inside a sound: what the machine makes up of it stays (module head)
        const most = Math.max(0, this.queue - TARGET);
        this.cover = Math.min(most, Math.max(this.cover, this.gapSamples * this.step));
        this.spareFrom = now;
      }
      this.closeGap();
      if (this.onsetAt !== 0) {
        this.logGap(this.onsetAt, (Date.now() - this.onsetAt) * 1000, GAP_KINDS.queue_wait); // the queued sound's wait
        this.onsetAt = 0;
      }
      this.primed = true;
      this.again = 0;
      this.fillAvg = fill;
      this.pos = 0;
      this.cur = this.pop() ?? 0;
      this.curSide = this.side;
      this.next = this.pop() ?? this.cur;
      this.nextSide = this.side;
      if (this.marks.read >= this.marks.next) this.take(this.marks.pass(), 0);
    }
    this.fillAvg += (fill - this.fillAvg) * SMOOTHING;
    const aim = this.aim();
    const error = (this.fillAvg - aim) / aim;
    this.steer = Math.max(-MAX_STEER, Math.min(MAX_STEER, error * GAIN));
    const step = this.step * (1 + this.steer);
    let starved = false;
    let missing = 0;
    for (let i = 0; i < out.length; i++) {
      if (starved) {
        out[i] = 0;
        if (right) right[i] = 0;
        missing++;
        continue;
      }
      const mean = this.cur + (this.next - this.cur) * this.pos;
      if (right) {
        const half = this.curSide + (this.nextSide - this.curSide) * this.pos;
        out[i] = mean + half;
        right[i] = mean - half;
      } else {
        out[i] = mean;
      }
      this.pos += step;
      while (this.pos >= 1) {
        this.pos -= 1;
        this.cur = this.next;
        this.curSide = this.nextSide;
        const v = this.pop();
        if (v === undefined) {
          starved = true;
          break;
        }
        this.next = v;
        this.nextSide = this.side;
        // a state whose sound has played: taken at this output sample (checked once per pop)
        if (this.marks.read >= this.marks.next) this.take(this.marks.pass(), i);
      }
    }
    if (starved) {
      this.underrunEvents++;
      this.dries.shift();
      this.dries.push(now);
      const soon =
        now - this.dryAt < AGAIN_WITHIN_MS && !this.rested && !this.keyed(now, 0) && !(this.talk && this.due > 0);
      this.again = soon ? Math.min(this.queue, AGAIN) : 0;
      this.dryAt = now;
      this.underrunSamples += missing;
      this.primed = false;
      // the cushion spent: primed again at the target, no gap longer than without a queue, or at `again`
      this.goal = TARGET;
      this.unsteady();
      if (this.gapStart === 0) {
        this.gapStart = now + ((out.length - missing) * 1000) / sampleRate;
        this.gapSamples = 0;
      }
      this.gapSamples += missing;
    }
    this.renderMotor(outputs[1]);
    this.report(fill);
    return true;
  }

  // The motor's speed and envelope on the second output's two channels, sample by sample, each taken state followed
  // from its sample on. A resting motor's quantum is zeros at once, and so is every quantum without the page's model.
  private renderMotor(control: Float32Array[] | undefined): void {
    const changes = this.changes;
    const m = this.motor;
    const speed = control?.[0];
    const level = control?.[1];
    if (m === null || speed === undefined) {
      if (m !== null) for (let c = 1; c < changes.length; c += 2) m.set(changes[c] === 1);
      changes.length = 0;
      speed?.fill(0);
      level?.fill(0);
      return;
    }
    if (changes.length === 0 && m.resting) {
      speed.fill(0);
      level?.fill(0);
      return;
    }
    let c = 0;
    for (let i = 0; i < speed.length; i++) {
      while (c < changes.length && (changes[c] ?? 0) <= i) {
        m.set(changes[c + 1] === 1);
        c += 2;
      }
      m.step();
      speed[i] = m.speed;
      if (level) level[i] = m.level;
    }
    // a state taken past the quantum's last sample (none: a quantum's samples are its indices) followed at once
    for (; c < changes.length; c += 2) m.set(changes[c + 1] === 1);
    changes.length = 0;
  }

  private logGap(start: number, us: number, kind: number): void {
    if (this.gaps.length < 3 * 64) this.gaps.push(start, Math.round(us), kind);
  }

  // a run dry is over: its silence, from its first silent sample until the ring is primed again (or a flush)
  private closeGap(): void {
    if (this.gapStart !== 0) {
      this.logGap(this.gapStart, (this.gapSamples * 1e6) / sampleRate, GAP_KINDS.ran_dry);
      this.gapStart = 0;
      this.gapSamples = 0;
    }
  }

  // the gaps since the last report, then the counters at their places, as the core reads them (ngfxe-app-driver's
  // `on_worklet`: `WORKLET_REPORT`, `WORKLET_COUNTER`)
  private report(fill: number): void {
    this.quanta++;
    if (this.quanta % this.reportEvery !== 0) {
      return;
    }
    if (this.gaps.length > 0) {
      this.port.postMessage(new Float64Array([WORKLET_REPORT.gaps, ...this.gaps]));
      this.gaps = [];
    }
    const c = new Float64Array(WORKLET_REPORT.counters_len);
    c[0] = WORKLET_REPORT.counters;
    c[WORKLET_COUNTER.rate] = sampleRate;
    c[WORKLET_COUNTER.underrun_events] = this.underrunEvents;
    c[WORKLET_COUNTER.underrun_samples] = this.underrunSamples;
    c[WORKLET_COUNTER.fill] = fill;
    c[WORKLET_COUNTER.target] = TARGET;
    c[WORKLET_COUNTER.steer_ppm] = Math.round(this.steer * 1e6);
    c[WORKLET_COUNTER.overflow] = this.overflow;
    c[WORKLET_COUNTER.received] = this.received;
    c[WORKLET_COUNTER.flushed] = this.flushed;
    c[WORKLET_COUNTER.trims] = this.trims;
    c[WORKLET_COUNTER.trimmed] = this.trimmed;
    this.port.postMessage(c);
  }
}

registerProcessor(WORKLET_NAME, NgfxePcm);

// a module (its names are its own), loaded by URL: nothing to export
export {};
