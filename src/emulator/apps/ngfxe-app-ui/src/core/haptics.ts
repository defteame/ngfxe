// SPDX-License-Identifier: MPL-2.0
// What this device can feel, and the page's way to it (`pageHaptics`): a phone key's press felt as a tick, and the
// running phone's vibra felt, seen and heard.
//
// - **Android's browsers** have the Vibration API: a tick of `TICK_MS` at the finger's down, inside its own event, and
//   the vibra followed by chunks of vibration (`VibraMirror`). Chrome takes a call only from a page the person has
//   touched once (sticky activation) and while the page is shown, as a running phone's page is.
// - **An iPhone's browsers** (all WebKit) have no Vibration API. Since iOS 18 a native switch, `<input type="checkbox"
//   switch>`, plays the system's tick when a trusted click toggles it during a gesture; a click from script does not
//   (WebKit asks for a gesture from January 2025, and from May 2026 treats a scripted click on a label as untrusted).
//   So the tick is the tap's own: the phone's stage area is a label holding a hidden switch
//   (`../features/phone/stage/TapArea.tsx`), and the click a tap gives as it lifts reaches the switch only after a tap
//   that pressed a key (`takeTap`; the switch is disabled otherwise). The tick comes at the lift, not the press; a long
//   hold may give none. A lasting vibration is out of a page's reach: the vibra is seen (the phone's edges buzzing) and
//   heard (`./buzz.ts`) instead. Before iOS 18 the switch gives no tick, so nothing is felt.
// - **Elsewhere** (a desktop browser, the desktop app's window, an iPad, a touch laptop): nothing in the device
//   vibrates.
//
// The buzz plays everywhere the phone's sound does.

import { MOTOR_OUTPUT } from "@ngfxe/core";
import { touchScreen } from "@ngfxe/ui-kit/env";

import { Buzz, buzzGraph, type BuzzControl } from "./buzz";

/** A key's tick on Android: long enough to feel, short enough to be a tick rather than a buzz, milliseconds. */
export const TICK_MS = 10;

/** The vibration given at each run of the vibra and renewed while it lasts, milliseconds. A renewed call replaces
 *  the running one (Chrome cancels it, then starts the next once the cancel is answered, leaving a gap), so a chunk
 *  is long enough for a ring's or a message's run to be one call; a page that stops answering stops the device
 *  within a chunk. */
export const VIBRA_CHUNK_MS = 2500;
/** The next chunk is asked for this long after the last, milliseconds: before it runs out. */
export const VIBRA_RENEW_MS = 2000;
/** The shortest run the device gives, milliseconds: a shorter motor run is held this long, so it is felt. */
export const VIBRA_MIN_MS = 40;

/** How a key's press is felt: Android's vibration at the finger's down, the iPhone's switch at the tap's lift, or
 *  nothing. */
type TickWay = "vibrate" | "tap" | "none";

/** What this device can do. */
export interface Feel {
  /** How a key's press is felt. */
  tick: TickWay;
  /** The device vibrates with the phone's vibra (Android). */
  vibra: boolean;
}

/** A device that feels nothing (a desktop's browser; the unit tests' default). */
export const NO_FEEL: Feel = { tick: "none", vibra: false };

/** The facts of the browser that choose the way. */
export interface Device {
  /** `navigator.vibrate` is a function. */
  vibrate: boolean;
  /** The browser runs on Android (its user agent's word). */
  android: boolean;
  /** An iPhone (an iPod's alike): every browser there is WebKit. */
  iphone: boolean;
  /** `<input type="checkbox" switch>` is known (WebKit since 17.4). */
  switchInput: boolean;
  /** A touch screen (`any-pointer: coarse`). */
  touch: boolean;
}

/** What a device can do, by its facts: a touch screen with the Vibration API vibrates, an iPhone's switch ticks at the
 *  tap, nothing else feels anything. */
export function feelOf(d: Device): Feel {
  if (d.touch && d.vibrate && (d.android || d.iphone)) return { tick: "vibrate", vibra: true };
  if (d.touch && d.iphone && d.switchInput) return { tick: "tap", vibra: false };
  return NO_FEEL;
}

/** This browser's facts. */
export function deviceOf(nav: Navigator, win: Window): Device {
  const ua = nav.userAgent;
  const platform = (nav as { userAgentData?: { platform?: string } }).userAgentData?.platform ?? "";
  // (the env adapter's: no media queries, no touch screen)
  const touch = touchScreen(win);
  return {
    vibrate: typeof (nav as { vibrate?: unknown }).vibrate === "function",
    android: platform === "Android" || /\bAndroid\b/.test(ua),
    iphone: /\b(iPhone|iPod)\b/.test(ua),
    switchInput: "switch" in (win as Window & typeof globalThis).HTMLInputElement.prototype,
    touch,
  };
}

/** The timers a `VibraMirror` runs on (the page's own, or a test's). */
export interface Timers {
  now(): number;
  after(ms: number, f: () => void): number;
  cancel(id: number): void;
}

/** The page's timers. */
const PAGE_TIMERS: Timers = {
  now: () => performance.now(),
  after: (ms, f) => window.setTimeout(f, ms),
  cancel: (id) => {
    window.clearTimeout(id);
  },
};

/** The device's vibration following the phone's vibra (Android): each run of the motor starts a chunk of vibration,
 *  renewed while it runs and cancelled at its end; a run shorter than `VIBRA_MIN_MS` is held that long. */
export class VibraMirror {
  readonly #vibrate: (ms: number) => void;
  readonly #t: Timers;
  #on = false;
  #since = 0;
  #renew: number | null = null;
  #stop: number | null = null;

  constructor(vibrate: (ms: number) => void, timers: Timers) {
    this.#vibrate = vibrate;
    this.#t = timers;
  }

  /** The device vibrates for the phone now (a key's tick waits: it would cut the vibration short). */
  get running(): boolean {
    return this.#on || this.#stop !== null;
  }

  /** The motor started or stopped. */
  set(on: boolean): void {
    if (on === this.#on) return;
    this.#on = on;
    if (on) {
      if (this.#stop !== null) this.#t.cancel(this.#stop);
      this.#stop = null;
      this.#since = this.#t.now();
      this.#chunk();
      return;
    }
    if (this.#renew !== null) this.#t.cancel(this.#renew);
    this.#renew = null;
    const left = this.#since + VIBRA_MIN_MS - this.#t.now();
    if (left <= 0) {
      this.#vibrate(0);
      return;
    }
    this.#stop = this.#t.after(left, () => {
      this.#stop = null;
      this.#vibrate(0);
    });
  }

  #chunk(): void {
    this.#vibrate(VIBRA_CHUNK_MS);
    this.#renew = this.#t.after(VIBRA_RENEW_MS, () => {
      this.#chunk();
    });
  }
}

/** What the test drivers read of the page's haptics (`window.__ngfxe.haptics()`). */
interface HapticsFacts {
  tick: TickWay;
  vibra: boolean;
  /** The device vibrates for the phone now. */
  vibrating: boolean;
  /** The buzz: on or off, its gain now (0: silent), and how many of its sources run (0 at rest). */
  buzz: { on: boolean; gain: number; sources: number };
}

/** The page's haptics: what the device can do, and the way to each. */
export interface Haptics {
  readonly feel: Feel;
  /** A finger pressed a phone key (inside its down's handler): Android's tick; on an iPhone, the tap's lift ticks. */
  tick(): void;
  /** The tap's click reached the stage's label (an iPhone's): whether it was a key's tap, to tick. Taken once. */
  takeTap(): boolean;
  /** The phone's vibra, followed by the device's vibration (Android's), on or off. */
  vibrate(on: boolean): void;
  /** The phone's vibra, followed by its buzz, on or off (the machine's, from the status). */
  buzz(on: boolean): void;
  /** The sink's motor as the page's sound is heard, followed by the buzz (null: the sound does not carry it). */
  buzzHeard(on: boolean | null): void;
  /** An on on the page's sound's way to the sink's motor, or none: the buzz keeps a set ready for it. */
  buzzAhead(on: boolean): void;
  /** The buzz's level as the person sets it, decibels (`./buzz.ts`'s `LEVEL`): a running buzz goes to it smoothly. */
  buzzLevel(db: number): void;
  /** The page's sound's sink (`Core.attachAudio`'s; null: none): the buzz's sets made in its context follow its motor,
   *  as the sound is heard. */
  sink(node: AudioNode | null): void;
  facts(): HapticsFacts;
  dispose(): void;
}

/** This page's haptics: the device's way (`feelOf`), and the buzz in the audio context `context` gives (the running
 *  phone's; null: none yet), through `output` (the phone's own output; else the context's destination). */
export function pageHaptics(
  context: () => BaseAudioContext | null,
  feel?: Feel,
  output?: (c: BaseAudioContext) => AudioNode,
): Haptics {
  const f = feel ?? feelOf(deviceOf(navigator, window));
  const vibrate = (ms: number) => {
    try {
      navigator.vibrate(ms);
    } catch {
      // a browser that refuses (no activation yet): nothing felt
    }
  };
  const mirror = new VibraMirror(vibrate, PAGE_TIMERS);
  // the sink's motor, where the page's sound has a sink in the buzz's context
  let sink: AudioNode | null = null;
  const control = (c: BaseAudioContext): BuzzControl | null =>
    sink !== null && sink.context === c ? { node: sink, output: MOTOR_OUTPUT } : null;
  const buzz = new Buzz(context, (c) => buzzGraph(c, output ? output(c) : c.destination, () => control(c)));
  let armed = false;
  return {
    feel: f,
    tick() {
      if (f.tick === "vibrate" && !mirror.running) vibrate(TICK_MS);
      else if (f.tick === "tap") armed = true;
    },
    takeTap() {
      const was = armed;
      armed = false;
      return was;
    },
    vibrate(on) {
      if (f.vibra) mirror.set(on);
    },
    buzz(on) {
      buzz.set(on);
    },
    buzzHeard(on) {
      buzz.heard(on);
    },
    buzzAhead(on) {
      buzz.ahead(on);
    },
    buzzLevel(db) {
      buzz.setLevel(db);
    },
    sink(node) {
      sink = node;
    },
    facts: () => ({ tick: f.tick, vibra: f.vibra, vibrating: mirror.running, buzz: buzz.facts() }),
    dispose() {
      mirror.set(false);
      buzz.dispose();
    },
  };
}
