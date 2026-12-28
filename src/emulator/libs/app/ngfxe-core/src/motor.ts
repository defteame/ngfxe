// SPDX-License-Identifier: MPL-2.0
// The vibra travels in the sound stream. The core posts "vibra-on", "vibra-off" and "vibra-none" (no longer carried: a
// pause, full speed, the phone ended or closed) on the PCM sink's port, in order with the PCM (ngfxe-app-driver's
// `driver/vibra.rs`). The sink (./audio-worklet.ts) applies each when the sound before it plays, behind the queue, so
// the buzz, a device's vibration and the phone's look follow what is heard, not what the machine has made.
//
// - **Marks** (`VibraMarks`): a state is placed at the ring's write total (samples stored) and taken when its read
//   total passes it. Every sample the ring lets go of counts as read (played, trimmed by a resync, cut by a key,
//   dropped before rendering or after a gap, flushed), so states in dropped sound are taken at once, in order, the
//   latest winning; a flush leaves the latest. The exception is the silence an onset drops to start a queued sound
//   (`onset`): a state sent in it belongs ahead of that sound, so the onset drops only the silence before the first
//   state and keeps the rest, played as the machine timed it. At most the queue's worth is kept (a state further back
//   moves to the first sample kept), so the sound waits only the queue. Only what is still in the ring is kept: a
//   silent ring holds its 50 ms target, so a state sent earlier has played by the onset. That is why a vibra-on counts
//   as a sound's start (./audio-worklet.ts's `loud`): sent in silence, it is the onset and the sound after it queues
//   behind it. A sample the ring has no room for is never stored, so a mark after an overflow stays with its sound.
// - **Motor** (`Motor`): the sink's second output, two channels at the context's rate: the motor's speed (0 to 1) and
//   the buzz's envelope, following the page's buzz model (`@ngfxe/app-ui`'s `src/core/buzz.ts`, its constants passed
//   in the node's options: `MotorModel`) sample by sample as Web Audio automation would: the speed lags up and down
//   (`setTargetAtTime`); the envelope opens on a lag and, at a stop, holds through the coast, then closes linearly.
// - **The page's port**: the page posts its own `MessageChannel` end on the node's port (`PAGE_PORT`) before the core
//   gets that port, so the sink has it before any core message; only the first such port is taken. Each heard state
//   goes there as `[state, time]` (1 on, 0 off, -1 no longer carried; the context time its sample plays, which
//   `heardAt` maps to the page's clock). Each change in the queued on count (`VibraMarks.ons`) goes as
//   `[AHEAD, time, ons]`: a rise at once, a fall when its sample plays, so whatever follows the motor can be ready
//   before an on's sound plays.

/** The sink's output that carries the motor: its speed on channel 0, the buzz's envelope on channel 1. */
export const MOTOR_OUTPUT = 1;

/** The vibra's state in the sound: on, off, or not carried (null: nothing sent yet, or the sound stopped). */
export type VibraState = boolean | null;

/** What the core posts on the sink's port for each state. */
export const VIBRA_ON = "vibra-on";
export const VIBRA_OFF = "vibra-off";
export const VIBRA_NONE = "vibra-none";

/** The state a message on the sink's port carries; undefined if none. */
export function vibraOf(data: unknown): VibraState | undefined {
  if (data === VIBRA_ON) return true;
  if (data === VIBRA_OFF) return false;
  if (data === VIBRA_NONE) return null;
  return undefined;
}

/** A state as the sink posts it to the page: 1 on, 0 off, -1 not carried. */
export function vibraCode(state: VibraState): number {
  return state === null ? -1 : state ? 1 : 0;
}

/** The state a sink code stands for (`vibraCode`'s inverse); undefined for anything else. */
export function vibraOfCode(code: unknown): VibraState | undefined {
  if (code === 1) return true;
  if (code === 0) return false;
  if (code === -1) return null;
  return undefined;
}

/** The code of the sink's message giving the queued on count: `[AHEAD, time, ons]`. */
export const AHEAD = 2;

/** The queued on count in a sink message, with its time (context seconds); null for anything else. */
export function aheadOf(said: unknown): { t: number; ons: number } | null {
  if (!Array.isArray(said) || said[0] !== AHEAD) return null;
  const t: unknown = said[1];
  const ons: unknown = said[2];
  if (typeof t !== "number" || typeof ons !== "number" || !Number.isInteger(ons) || ons < 0) return null;
  return { t, ons };
}

/** The `type` of the page's message carrying its port to the sink (its one transferred port). */
export const PAGE_PORT = "ngfxe-page-port";

/** Whether a message on the sink's port brings the page's own port (`PAGE_PORT`, exactly one port). */
export function isPagePort(data: unknown, ports: readonly MessagePort[]): boolean {
  return (
    typeof data === "object" && data !== null && (data as { type?: unknown }).type === PAGE_PORT && ports.length === 1
  );
}

/** The states in the sound: placed where they are sent, taken where the sound is let go of (module head). */
export class VibraMarks {
  /** Samples the ring has stored since its start. */
  written = 0;
  /** Samples it has let go of: played, trimmed, cut, dropped, flushed. */
  read = 0;
  /** The state taken last (null: none yet, or not carried). */
  heard: VibraState = null;
  readonly #marks: { at: number; state: VibraState }[] = [];
  #ons = 0;

  /** The read total the next mark waits for (Infinity: none waits). */
  get next(): number {
    return this.#marks[0]?.at ?? Infinity;
  }

  /** How many ons are placed and not yet taken. */
  get ons(): number {
    return this.#ons;
  }

  /** Places a sent state where the sound stored so far ends. */
  place(state: VibraState): void {
    this.#marks.push({ at: this.written, state });
    if (state === true) this.#ons++;
  }

  /** Lets go of `n` samples (0: only takes marks already passed), taking the marks passed in order, the latest winning;
   *  returns the state now heard if it changed, else undefined. */
  pass(n = 0): VibraState | undefined {
    this.read += n;
    if (this.read < this.next) return undefined;
    const was = this.heard;
    for (let m = this.#marks[0]; m !== undefined && m.at <= this.read; m = this.#marks[0]) {
      this.#marks.shift();
      if (m.state === true) this.#ons--;
      this.heard = m.state;
    }
    return this.heard === was ? undefined : this.heard;
  }

  /** Of the `n` silent samples queued before a sound starts queueing (its onset), keeps at most `most` (the queue's):
   *  drops the silence before the first state sent in them and keeps the last sample before that state and all after
   *  it, so those states play ahead of the sound as the machine timed them; past `most` it drops the oldest too,
   *  moving a state in them to the first sample kept. Returns how many samples it drops (all `n` when no state was
   *  sent in them). */
  onset(n: number, most: number): number {
    const before = Math.min(n, Math.max(0, this.next - this.read - 1));
    const drop = Math.max(n - most, before);
    this.read += drop;
    for (const m of this.#marks) {
      if (m.at > this.read) break;
      m.at = this.read + 1;
    }
    return drop;
  }
}

/** The motor model the sink takes (`@ngfxe/app-ui`'s `BUZZ`): the speed's lags up and down, the envelope's opening
 *  lag, its hold through the coast and its close, in seconds; and its level while running. */
export interface MotorModel {
  tauUp: number;
  tauDown: number;
  opening: number;
  hold: number;
  fadeOut: number;
  peak: number;
}

/** The `MotorModel` in a node's options (`processorOptions.motor`) when every field is a finite number and the lags and
 *  close are above 0; else null. */
export function motorModelOf(x: unknown): MotorModel | null {
  if (typeof x !== "object" || x === null) return null;
  const m = x as Record<string, unknown>;
  const keys = ["tauUp", "tauDown", "opening", "hold", "fadeOut", "peak"] as const;
  for (const k of keys) {
    const v = m[k];
    if (typeof v !== "number" || !Number.isFinite(v) || v < 0) return null;
  }
  const n = m as unknown as MotorModel;
  return n.tauUp > 0 && n.tauDown > 0 && n.opening > 0 && n.fadeOut > 0 ? n : null;
}

/** The motor's speed and envelope, one sample at a time (module head). */
export class Motor {
  /** The speed, 0 to 1. */
  speed = 0;
  /** The envelope's level. */
  level = 0;
  #on = false;
  /** Samples of the hold left, at a stop. */
  #hold = 0;
  /** The close's step a sample, once the hold is over. */
  #fade = 0;
  readonly #up: number;
  readonly #down: number;
  readonly #open: number;
  readonly #holdN: number;
  readonly #fadeN: number;
  readonly #peak: number;

  constructor(m: MotorModel, rate: number) {
    this.#up = Math.exp(-1 / (m.tauUp * rate));
    this.#down = Math.exp(-1 / (m.tauDown * rate));
    this.#open = Math.exp(-1 / (m.opening * rate));
    this.#holdN = Math.round(m.hold * rate);
    this.#fadeN = Math.max(1, Math.round(m.fadeOut * rate));
    this.#peak = m.peak;
  }

  /** Whether it runs. */
  get on(): boolean {
    return this.#on;
  }

  /** Off, still and silent: speed and envelope at zero (a quantum of it costs no work). */
  get resting(): boolean {
    return !this.#on && this.speed < 1e-6 && this.level === 0;
  }

  /** Starts or stops it from where it is: on, the speed rises and the envelope opens; off, the speed coasts down and
   *  the envelope holds, then closes linearly. */
  set(on: boolean): void {
    if (on === this.#on) return;
    this.#on = on;
    if (!on) {
      this.#hold = this.#holdN;
      this.#fade = this.level / this.#fadeN;
    }
  }

  /** The next sample. */
  step(): void {
    if (this.#on) {
      this.speed = 1 + (this.speed - 1) * this.#up;
      this.level = this.#peak + (this.level - this.#peak) * this.#open;
      return;
    }
    this.speed *= this.#down;
    if (this.speed < 1e-9) this.speed = 0;
    if (this.#hold > 0) {
      this.#hold--;
    } else if (this.level > 0) {
      this.level = Math.max(0, this.level - this.#fade);
    }
  }
}

/** What a context's output timestamp gives (`AudioContext.getOutputTimestamp()`). */
interface OutputTimestamp {
  contextTime?: number;
  performanceTime?: number;
}

/** The context's clocks as `heardAt` reads them. */
export interface HeardClock {
  currentTime: number;
  getOutputTimestamp?: () => OutputTimestamp;
  outputLatency?: number;
  baseLatency?: number;
}

/** The browser is Firefox, as its user agent says (on an iPhone it is WebKit and says `FxiOS`). */
function onFirefox(): boolean {
  const nav = (globalThis as { navigator?: { userAgent?: string } }).navigator;
  return /\bFirefox\//.test(nav?.userAgent ?? "");
}

/** When the sample at context time `t` reaches the output, on the page's clock (`performance.now()` ms; `now` is its
 *  reading): from the context's output timestamp when it has one, else from its clock and output latency.
 *
 *  Firefox is asked for neither, only for the base latency, so there the time is early by what the output adds: either
 *  question can lock the page for good against the browser's own sound threads, mostly as the sound starts (Mozilla's bug
 *  2087988, seen on Linux in Firefox 162). Not needed from Firefox 164. */
export function heardAt(t: number, c: HeardClock, now: number): number {
  if (onFirefox()) return now + (t - c.currentTime + (c.baseLatency ?? 0)) * 1000;
  const ts = c.getOutputTimestamp?.();
  if (ts?.contextTime !== undefined && ts.performanceTime !== undefined && ts.performanceTime > 0) {
    return ts.performanceTime + (t - ts.contextTime) * 1000;
  }
  const latency = c.outputLatency ?? c.baseLatency ?? 0;
  return now + (t - c.currentTime + latency) * 1000;
}
