// SPDX-License-Identifier: MPL-2.0
// The page's sound: one AudioContext, made inside the person's click and kept playing: resumed whenever it is not
// running, replaced where it cannot play again. The core plays the phone's sound into it (the store attaches it, again
// after a replacement).
//
// Chrome (153, measured: a page hidden behind another tab, frozen and made active again) and Firefox keep a running
// context running, and resume a suspended one outside a gesture once the page had the person's activation. WebKit
// (Safari and every iOS browser; read in its source and bug reports, not measured on a device) suspends it as
// `interrupted` while the page is in the background, during a call or Siri, while another app plays or the screen is
// locked. The interruption's end resumes it if allowed (`AudioContext::mayResumePlayback`; never a context the page
// suspended itself, so the page never suspends at hide), else leaves it `suspended`. This can fail: the context stays
// `interrupted` after the page comes back (bug 276016, iOS 17.5; bug 273511), or reads `running` with its clock stopped
// (bugs 263627 and 276016's later comments, 217606 on iOS 14), mended by a suspend and a resume, or only by a new
// context. A `resume()` WebKit refuses never settles: it waits for `running` (`AudioContext::resumeRendering`).
//
// So:
// - At each gesture (`RESUMING`) and when the page comes back (`visibilitychange` to visible, `pageshow`, `statechange`
//   out of `interrupted`), a context neither `running` nor `closed` is resumed.
// - A running context's clock is watched after it starts running and after the page comes back (`watchClock`), read
//   each `LOOK_MS` until it has kept moving for `WATCH_MS`. Unmoved for `STALL_MS`, it stands still: its sound is held,
//   and the context is suspended and resumed once. Two readings `STALL_MS` apart are not enough: a resumed clock can
//   move a moment and stand still [D: in Chrome, the resume answered 1.1 s after the tap, the clock 0.15 s on and then
//   still; the two readings lay round its last move, and the page read its sound as on].
// - A clock that has never started is not one that stopped. A new context reads `running` before its audio device takes
//   the first sound, its clock at 0 meanwhile [D: 1.0 to 1.7 s on a virtual output of a plain page, 8 starts of 8]; a
//   suspend and a resume, or a new context, only begins that wait again and loses the first sound. So until it has
//   played `STARTED_S` a context has `START_MS` with nothing held, mended or replaced. After that its sound is held,
//   and still the page starts it again by itself never: a slower output may yet start, and the hold goes as it does.
//   The person's next tap replaces it, and the new context has its own `START_MS`.
// - A gesture on a context whose clock is known to stand still replaces it at once. `CHECK_MS` after any other (and
//   `RECHECK_MS` after that), a context still not running, or running with its clock stopped, is replaced inside the gesture's activation and the old one closed. WebKit forwards a gesture to a timer
//   set within a second (`DOMTimer`) and keeps an activation five seconds (`LocalDOMWindow`); Chrome five. A context
//   Chromium still reads `suspended` is its audio device starting late: it waits until `RESUME_PENDING_MS` instead.
// - A context that a tap resumed out of `interrupted` is judged by the same watch from when it runs again: its clock
//   standing still, it is replaced on that tap or, the activation gone, its sound is held until the next tap replaces
//   it. Each replacement's reason is kept for the test drivers (`replacedFor`); the listeners (the store) hear of each
//   new context and whether its sound is held.
//
// After the page's microphone the context is suspended for a moment once (`rest`, asked by `./micSession.ts`), so that
// no sound of the page's keeps an iPhone in the microphone's quieter way of playing. It waits for a quiet moment, and
// never runs beside a return from the background, a tap's check or a mend. Whatever fails in it, the context is resumed.
//
// A sound kept whole (LLE mode's WAVs) plays through the same context (`play`), one at a time, with the phone's output
// (`output`) lowered to silence meanwhile (`DUCK_S`): the live sound and its recording drown each other out, and summed
// they clip.

import { chromiumBrowser } from "../shared/lib/browser";

/** The events that resume the page's sound: those that carry the person's activation. A mouse gives it at pointerdown,
 *  a finger only at pointerup and touchend (pointerdown alone leaves a phone started without a click silent under a
 *  finger), a key at keydown. */
export const RESUMING = ["pointerdown", "pointerup", "touchend", "click", "keydown"] as const;

/** How long after a gesture the context is checked again, milliseconds: a resume WebKit refused is still waiting then;
 *  an allowed one takes effect in a few. Within WebKit's second for a gesture forwarded to a timer. */
export const CHECK_MS = 400;
/** A running context whose clock had not moved at the gesture's check is looked at once more this much later. */
export const RECHECK_MS = 200;
/** How long after a gesture a context Chromium still reads `suspended` (the gesture's resume unanswered) is checked
 *  again, each `RECHECK_MS`, before it is replaced, milliseconds. Chromium's resume starts the audio device, which a
 *  loaded host can delay past `CHECK_MS`; waiting keeps the page's context. Bounded inside the gesture's activation
 *  (about five seconds in Chrome and WebKit), with room for a new context's start. WebKit's refusal reads
 *  `interrupted`, and a rejected resume ends the wait at once; a closed context, or a running one whose clock stands
 *  still, is replaced at `CHECK_MS` (and `RECHECK_MS`). */
export const RESUME_PENDING_MS = 2000;
/** How long a running context's clock may stand still once it has started, before its sound is held or, the context
 *  resumed out of an interruption by a tap, it is replaced on that tap. A clock moves a render quantum (about 3 ms) at
 *  a time, or as much as its device takes at once (50 ms on a virtual output [D]). */
export const STALL_MS = 400;
/** How often a clock is read while it is watched, milliseconds [S]. */
export const LOOK_MS = 100;
/** How long a clock is watched once it moves, milliseconds [S]: a resumed one that is going to stop has stopped within
 *  a moment, and a tap's activation (about five seconds) must still be there to replace it. */
export const WATCH_MS = 3000;
/** How long a context that runs may take to play its first `STARTED_S` before its sound is held, milliseconds [S]:
 *  three times the slowest start measured (1.7 s, a virtual output), for a headset that must wake first. */
export const START_MS = 5000;
/** A context has started once its clock reads this much, seconds [S]: a device can take its first buffer (10 to 50 ms)
 *  before it runs. */
export const STARTED_S = 0.1;
/** A context made to replace another is not replaced in turn for this long: a call that holds the phone's audio refuses
 *  every new one too. */
export const REPLACE_GAP_MS = 3000;

/** How often the phone's output is listened to while a rest waits (`PageSound.rest`), milliseconds [S]. */
export const LISTEN_MS = 100;
/** How long the output must have been quiet before the rest, milliseconds [S]. */
export const QUIET_MS = 300;
/** How long a rest waits for a quiet moment before it comes anyway, milliseconds [S]. */
export const QUIET_WAIT_MS = 4000;
/** Below this the output is quiet, of full scale [S]: 54 dB down. */
const QUIET_LEVEL = 0.002;
/** The latest samples of the output each look hears: a third of a second at 48 kHz, so that a look that comes late
 *  misses nothing. */
const HEARD_SAMPLES = 16_384;
/** How long the rest waits for the browser to suspend the context before it goes on without, milliseconds [S]. */
export const SUSPEND_MS = 500;
/** How often a context is looked at after a rest, to be asked again where it does not run, milliseconds [S], and how
 *  many times. */
export const WAKE_MS = 500;
export const WAKES = 6;

/** What the page's sound uses of the browser (the tests give their own). */
export interface AudioHost {
  /** A new AudioContext; throws where the browser makes none. */
  make(): AudioContext;
  /** Where the person's gestures and the page's `pageshow` are heard. */
  window: EventTarget;
  /** Where the page's visibility is heard and read. */
  document: EventTarget & { readonly visibilityState: string };
  /** Whether the page holds the person's activation now (HTML's transient activation); true where the browser does not
   *  say. */
  active(): boolean;
  /** The browser is Chromium's (Chrome, Edge, the desktop app's WebView2): a resume it has not answered yet is its
   *  audio device starting (`RESUME_PENDING_MS`). */
  chromium: boolean;
  /** A clock, milliseconds. */
  now(): number;
}

/** The options of the page's AudioContext: interactive latency, or a hint in seconds where the test drivers ask for one
 *  (`window.__ngfxe.audioLatency`, `./page.ts`) to measure with the queue off, a larger output buffer standing in for a
 *  phone's. */
export function contextOptions(latencyHint: number | null = null): AudioContextOptions {
  return { latencyHint: latencyHint ?? "interactive" };
}

/** The browser's own host; `latencyHint` gives the next context's hint (`contextOptions`). */
export function browserAudioHost(latencyHint: () => number | null = () => null): AudioHost {
  return {
    make: () => new AudioContext(contextOptions(latencyHint())),
    window,
    document,
    active: () => (navigator as { userActivation?: { isActive: boolean } }).userActivation?.isActive ?? true,
    now: () => performance.now(),
    chromium: chromiumBrowser(),
  };
}

/** How fast the phone's own output is lowered and raised again round a kept sound: a time constant, seconds. */
const DUCK_S = 0.015;

/** A sound kept whole playing (`PageSound.play`). */
export interface Playing {
  /** Its length, seconds. */
  seconds: number;
  /** Resolves once it is over: played to its end, stopped, or let go with its context. */
  ended: Promise<void>;
  stop(): void;
}

/** Why the page replaced a context: `not-running`, still not running at a gesture's check (its resume refused, rejected
 *  or unanswered); `clock-still`, running with its clock known to stand still at a gesture, or unmoved from it to its
 *  check (never a clock still given its time to start); `resume-still`, resumed out of an interruption by a tap, its clock standing still once it
 *  ran again. */
type ReplacedFor = "not-running" | "clock-still" | "resume-still";

/** The page's sound as the test drivers read it. */
interface SoundState {
  /** The current context's state, or null before one is made. */
  state: string | null;
  held: boolean;
  /** Its clock stopped while it reads `running`, or had not started after `START_MS`. */
  stalled: boolean;
  /** Contexts made, and how many of them replaced another. */
  made: number;
  replaced: number;
  /** Why the latest replacement was made, or null before one. */
  replacedFor: ReplacedFor | null;
  /** A sound kept whole playing, and the phone's own output's level on the current context (null: none made). */
  playing: boolean;
  out: number | null;
}

export interface PageSound {
  /** The page's context: made at the first ask (inside the person's click), resumed where it is not running; null
   *  where the browser makes none. */
  context(): AudioContext | null;
  /** Tells `f` of each change: the context (a new one once the page replaced it) and whether its sound is held back
   *  (not running, or running with its clock stopped). */
  listen(f: (context: AudioContext, held: boolean) => void): void;
  /** The phone's output on the context `c`: the node the core's sound goes through to the speakers, lowered to silence
   *  while a sound kept whole plays. */
  output(c: AudioContext): AudioNode;
  /** Plays a sound kept whole (its WAV) through the page's context, asked inside the person's click, with the phone's
   *  own output lowered meanwhile. A new one stops the one before. Rejects where the browser makes no context or cannot
   *  read the sound. */
  play(wav: Blob): Promise<Playing>;
  /** Suspends the page's context once, runs `turn` while it stands and resumes it: at the first quiet moment of the
   *  phone's output, or after `QUIET_WAIT_MS` without one. It waits while the page is hidden and while its sound is
   *  held, watched or looked at after a tap. `turn` runs even where the browser suspends nothing, and the context is
   *  resumed even where `turn` throws. Gives what calls it off: `turn` no longer runs. */
  rest(turn: () => void): () => void;
  /** For the test drivers. */
  debug(): SoundState;
  /** Its listeners removed, its context closed. */
  dispose(): void;
}

/** A resume asked of a context, as it stands; `waiting`: the gesture's check waiting on it (looked at once it
 *  rejects). */
interface Ask {
  c: AudioContext;
  state: "pending" | "done" | "rejected";
  waiting: (() => void) | null;
}

/** A rest asked for (`PageSound.rest`). */
interface Rest {
  /** What runs while the context stands; null once it ran or was called off. */
  turn: (() => void) | null;
  /** Since when the sound has played on, and since when it has been quiet; null: not now. */
  since: number | null;
  quietSince: number | null;
}

export function pageSound(host: AudioHost): PageSound {
  let current: AudioContext | null = null;
  let stalled = false;
  let made = 0;
  let replaced = 0;
  let replacedFor: ReplacedFor | null = null;
  let replacedAt = -Infinity;
  /** Since the page came back its context was suspended and resumed once (the mend is tried once a return), or a tap's
   *  resume left its clock still. */
  let mended = false;
  let check: ReturnType<typeof setTimeout> | null = null;
  /** When the gesture whose check is waiting came. */
  let checkSince = 0;
  /** A tap found the context `interrupted`: its clock is judged from the time it runs again (`watchClock`), and the
   *  context replaced on that tap if it stands still. */
  let tapResumes = false;
  /** When the current context last began to run (`host.now()`). */
  let runsSince = -Infinity;
  /** What the clock read when it was last found standing still (`stalled`). */
  let stoodAt = -1;
  /** The resume the latest gesture asked, as it stands; `waiting`: a check waiting on it, looked at once it rejects. */
  let asked: Ask | null = null;
  let probe: ReturnType<typeof setTimeout> | null = null;
  const listeners: ((context: AudioContext, held: boolean) => void)[] = [];
  /** The phone's output on each context (`output`). */
  const outputs = new WeakMap<AudioContext, GainNode>();
  /** The sound kept whole playing, and the plays asked for (an older one, its sound read late, is let go). */
  let playing: { c: AudioContext; src: AudioBufferSourceNode; done: () => void } | null = null;
  let plays = 0;
  /** The rest that waits for its moment, its next look, and what it hears the output with. */
  let due: Rest | null = null;
  let dueLook: ReturnType<typeof setTimeout> | null = null;
  let ear: { c: AudioContext; out: GainNode; node: AnalyserNode; heard: Float32Array<ArrayBuffer> } | null = null;
  /** The context is being suspended and resumed by a rest: not running, and no news. */
  let resting = false;
  let wakeAt: ReturnType<typeof setTimeout> | null = null;

  const visible = () => host.document.visibilityState === "visible";
  const stopped = (c: AudioContext) => c.state !== "running" && c.state !== "closed";
  const held = (c: AudioContext) => (stopped(c) && !resting) || stalled;
  const tell = () => {
    const c = current;
    if (c) for (const f of listeners) f(c, held(c));
  };
  const setStalled = (s: boolean) => {
    if (s === stalled) return;
    stalled = s;
    tell();
  };
  /** Asks `c` to resume, and gives the ask as it stands (a gesture's check reads it). */
  const resume = (c: AudioContext): Ask => {
    const a: Ask = { c, state: "pending", waiting: null };
    // never awaited: a resume WebKit refuses waits for `running` (the gesture's check sees it waiting)
    try {
      void c.resume().then(
        () => {
          a.state = "done";
        },
        () => {
          a.state = "rejected";
          // a check waiting on this resume looks at once: nothing is left to wait for
          const w = a.waiting;
          a.waiting = null;
          if (w && check !== null) {
            clearTimeout(check);
            check = null;
            w();
          }
        },
      );
    } catch {
      // a context that cannot even be asked: the gesture's check replaces it
      a.state = "rejected";
    }
    return a;
  };

  /** Running, its device not taking sound yet: nothing to mend or to replace. */
  const starting = (c: AudioContext) => c.currentTime < STARTED_S && !stalled && host.now() - runsSince < START_MS;
  /** A replacement may be made now: the person's activation there, the last one long enough ago. */
  const mayReplace = () => host.active() && host.now() - replacedAt >= REPLACE_GAP_MS;

  /** Watches the context's clock from now, a reading each `LOOK_MS`, until it has kept moving for `WATCH_MS`. Unmoved
   *  for `STALL_MS`, its time to start over, it stands still: a context a tap resumed is replaced on that tap; any
   *  other's sound is held and, once a return and only where it has played, it is suspended and resumed (WebKit bugs
   *  263627, 276016). The watch goes on over a hold, which goes by itself as the clock moves. */
  const watchClock = (c: AudioContext) => {
    if (probe !== null) clearTimeout(probe);
    let last = c.currentTime;
    let movedAt = host.now();
    let movesSince: number | null = null;
    const look = () => {
      probe = null;
      if (c !== current || c.state !== "running" || !visible()) return;
      const now = host.now();
      if (c.currentTime !== last) {
        last = c.currentTime;
        movedAt = now;
        movesSince ??= now;
        setStalled(false);
        if (now - movesSince >= WATCH_MS) {
          tapResumes = false;
          return;
        }
      } else if (now - movedAt >= STALL_MS && !starting(c)) {
        movesSince = null;
        if (tapResumes) {
          // the tap's resume did not bring it back: a new context on that tap, else on the next (`looked`)
          tapResumes = false;
          mended = true;
          if (mayReplace()) {
            replace(c, "resume-still");
            return;
          }
        }
        stoodAt = last;
        setStalled(true);
        if (!mended && last >= STARTED_S) {
          mended = true;
          c.suspend()
            .then(() => c.resume())
            .catch(() => undefined);
          return;
        }
      }
      probe = setTimeout(look, LOOK_MS);
    };
    probe = setTimeout(look, LOOK_MS);
  };
  /** The current context runs from now. */
  const runs = (c: AudioContext) => {
    runsSince = host.now();
    watchClock(c);
  };

  const watch = (c: AudioContext) => {
    let was = c.state;
    c.addEventListener("statechange", () => {
      // a context replaced: its own closing is no news
      if (c !== current) return;
      const now = c.state;
      // out of an interruption, not running (WebKit leaves it suspended where the interruption's end does not resume
      // it): resumed at once, the page being in front
      if (was === "interrupted" && stopped(c) && visible()) resume(c);
      was = now;
      if (now === "interrupted") tapResumes = false;
      // a hold for a clock standing still stays until the clock moves (`watchClock`): the suspend and resume meant to
      // mend it may not
      if (now === "running") {
        resting = false;
        runs(c);
      }
      tell();
    });
  };

  const make = (): AudioContext | null => {
    let c: AudioContext;
    try {
      c = host.make();
    } catch {
      return null;
    }
    made++;
    watch(c);
    return c;
  };

  const outputOf = (c: AudioContext): GainNode => {
    let g = outputs.get(c);
    if (!g) {
      g = c.createGain();
      g.connect(c.destination);
      outputs.set(c, g);
    }
    return g;
  };
  /** The phone's own output lowered to silence (`down`) or raised again, smoothly. */
  const duck = (c: AudioContext, down: boolean) => {
    const g = outputs.get(c);
    if (!g || c.state === "closed") return;
    g.gain.cancelScheduledValues(c.currentTime);
    g.gain.setTargetAtTime(down ? 0 : 1, c.currentTime, DUCK_S);
  };
  /** The sound kept whole playing stopped, the phone's output raised again. */
  const endPlaying = () => {
    const p = playing;
    if (!p) return;
    playing = null;
    p.src.onended = null;
    try {
      p.src.stop();
      p.src.disconnect();
    } catch {
      // stopped already, or its context closed
    }
    duck(p.c, false);
    p.done();
  };

  /** Replaces a context that cannot play again (its resume refused or still waiting, or its clock stopped) inside the
   *  gesture's activation: a new one is made and resumed, then the old one closed, so the browser's audio session is
   *  kept. */
  const replace = (old: AudioContext, why: ReplacedFor) => {
    const c = make();
    if (!c) return;
    // a sound kept whole playing on the old one goes with it
    if (playing?.c === old) endPlaying();
    current = c;
    resting = false;
    stalled = false;
    tapResumes = false;
    replaced++;
    replacedFor = why;
    replacedAt = host.now();
    if (stopped(c)) resume(c);
    else runs(c);
    try {
      void old.close().catch(() => undefined);
    } catch {
      // closed already
    }
    tell();
  };

  const looked = (c: AudioContext, from: number, again: boolean) => {
    check = null;
    if (c !== current || c.state === "closed" || !visible()) return;
    // a rest under way: it resumes the context itself, looked at then
    if (resting) {
      check = setTimeout(() => {
        looked(c, from, again);
      }, RECHECK_MS);
      return;
    }
    // running, and either yet to start or resumed out of an interruption by the tap: the watch judges it (`watchClock`)
    if (c.state === "running" && (starting(c) || tapResumes)) return;
    if (c.state === "running" && c.currentTime !== from) {
      // moved since the tap: a hold goes once the watch sees it move on
      if (stalled) watchClock(c);
      return;
    }
    // running, its clock not moved yet: a resume that has only now taken effect, or a clock that stopped
    if (c.state === "running" && !again) {
      const t = c.currentTime;
      check = setTimeout(() => {
        looked(c, t, true);
      }, RECHECK_MS);
      return;
    }
    // Chromium starting its audio device: still `suspended`, the gesture's own resume not answered — looked at again
    // until `RESUME_PENDING_MS` after the gesture, not replaced (its rejection ends the wait at once)
    const waited = host.now() - checkSince;
    const ask = asked;
    if (
      host.chromium &&
      c.state === "suspended" &&
      ask?.c === c &&
      ask.state === "pending" &&
      waited < RESUME_PENDING_MS
    ) {
      const look = () => {
        ask.waiting = null;
        looked(c, from, again);
      };
      ask.waiting = look;
      check = setTimeout(look, Math.min(RECHECK_MS, RESUME_PENDING_MS - waited));
      return;
    }
    // no activation (a finger still down, or the tap gone by): the autoplay rule holds it, so it is not replaced
    if (!mayReplace()) return;
    replace(c, c.state === "running" ? "clock-still" : "not-running");
  };

  const gesture = () => {
    const c = current;
    if (!c || c.state === "closed") return;
    if (stalled && c.state === "running" && c.currentTime === stoodAt && mayReplace()) {
      replace(c, "clock-still");
      return;
    }
    const interrupted = c.state === "interrupted";
    if (stopped(c)) asked = resume(c);
    if (check === null) {
      const from = c.currentTime;
      checkSince = host.now();
      check = setTimeout(() => {
        looked(c, from, false);
      }, CHECK_MS);
    }
    // a finger's pointerdown sets the check, its pointerup lets the resume through: either finds it interrupted
    if (interrupted) tapResumes = true;
  };

  const back = () => {
    const c = current;
    if (!c || c.state === "closed" || !visible()) return;
    mended = false;
    tapResumes = false;
    if (stopped(c)) resume(c);
    else watchClock(c);
  };

  const deafen = () => {
    if (!ear) return;
    try {
      ear.out.disconnect(ear.node);
    } catch {
      // gone with its context
    }
    ear = null;
  };
  /** Nothing is heard of the page now: no sound kept whole, and the output quiet in all of its latest samples. */
  const quiet = (c: AudioContext): boolean => {
    if (playing) return false;
    const out = outputs.get(c);
    if (!out) return true;
    try {
      if (ear?.c !== c) {
        deafen();
        const node = c.createAnalyser();
        node.fftSize = HEARD_SAMPLES;
        out.connect(node);
        // it hears from now on
        ear = { c, out, node, heard: new Float32Array(HEARD_SAMPLES) };
        return false;
      }
      ear.node.getFloatTimeDomainData(ear.heard);
      return ear.heard.every((v) => Math.abs(v) < QUIET_LEVEL);
    } catch {
      // nothing to hear it with: the rest comes in its time
      return false;
    }
  };
  const take = (r: Rest) => {
    const turn = r.turn;
    r.turn = null;
    try {
      turn?.();
    } catch {
      // the sound goes on whatever the browser says of it
    }
  };
  /** The context resumed after a rest, and looked at `WAKES` times: found not running (its resume refused, or a late
   *  suspend), it is held as any context that does not play and asked again; the person's tap resumes or replaces it. */
  const wake = (c: AudioContext, times: number) => {
    wakeAt = setTimeout(() => {
      wakeAt = null;
      resting = false;
      if (c !== current || !visible()) return;
      tell();
      if (stopped(c)) resume(c);
      if (times > 1) wake(c, times - 1);
    }, WAKE_MS);
  };
  const suspendFor = (c: AudioContext, r: Rest) => {
    resting = true;
    // a clock that stands still after it may be mended, whatever was mended before
    mended = false;
    if (wakeAt !== null) clearTimeout(wakeAt);
    let gone = false;
    const goOn = () => {
      if (gone) return;
      gone = true;
      clearTimeout(late);
      take(r);
      if (c !== current) return;
      resume(c);
      wake(c, WAKES);
    };
    const late = setTimeout(goOn, SUSPEND_MS);
    try {
      c.suspend().then(goOn, goOn);
    } catch {
      goOn();
    }
  };
  /** The waiting rest looks whether its moment has come. */
  const lookDue = () => {
    dueLook = null;
    const r = due;
    if (!r) return;
    const c = current;
    if (!c || c.state === "closed") {
      // the page plays nothing that could hold it up
      due = null;
      take(r);
      return;
    }
    if (!visible() || stopped(c) || stalled || starting(c)) {
      r.since = null;
      r.quietSince = null;
    } else {
      const now = host.now();
      r.since ??= now;
      if (!quiet(c)) r.quietSince = null;
      else r.quietSince ??= now;
      const come = (r.quietSince !== null && now - r.quietSince >= QUIET_MS) || now - r.since >= QUIET_WAIT_MS;
      // never beside a tap's check or a watch after a return: they would take the rest for a context that stopped
      if (come && check === null && probe === null) {
        due = null;
        deafen();
        suspendFor(c, r);
        return;
      }
    }
    dueLook = setTimeout(lookDue, LISTEN_MS);
  };
  const noMoreDue = () => {
    if (dueLook !== null) clearTimeout(dueLook);
    dueLook = null;
    due = null;
    deafen();
  };

  for (const kind of RESUMING) host.window.addEventListener(kind, gesture, true);
  host.document.addEventListener("visibilitychange", back);
  host.window.addEventListener("pageshow", back);

  const context = () => {
    if (!current) {
      current = make();
      if (current) {
        if (!stopped(current)) runs(current);
        tell();
      }
    }
    if (current && stopped(current)) resume(current);
    return current;
  };

  return {
    context,
    listen(f) {
      listeners.push(f);
    },
    output: outputOf,
    async play(wav) {
      endPlaying();
      const turn = ++plays;
      const c = context();
      if (!c) throw new Error("this browser plays no sound here");
      const buffer = await c.decodeAudioData(await wav.arrayBuffer());
      // another play asked for meanwhile, or the context replaced: this one is over before it starts
      if (turn !== plays || c !== current) {
        return { seconds: buffer.duration, ended: Promise.resolve(), stop: () => undefined };
      }
      endPlaying();
      const src = c.createBufferSource();
      src.buffer = buffer;
      src.connect(c.destination);
      let done: () => void = () => undefined;
      const ended = new Promise<void>((ok) => {
        done = ok;
      });
      const me = { c, src, done };
      src.onended = () => {
        if (playing !== me) return;
        playing = null;
        duck(c, false);
        done();
      };
      playing = me;
      duck(c, true);
      src.start();
      return {
        seconds: buffer.duration,
        ended,
        stop: () => {
          if (playing === me) endPlaying();
        },
      };
    },
    rest(turn) {
      noMoreDue();
      const r: Rest = { turn, since: null, quietSince: null };
      due = r;
      lookDue();
      return () => {
        r.turn = null;
        if (due === r) noMoreDue();
      };
    },
    debug: () => ({
      state: current?.state ?? null,
      held: current ? held(current) : false,
      stalled,
      made,
      replaced,
      replacedFor,
      playing: playing !== null,
      out: current ? (outputs.get(current)?.gain.value ?? null) : null,
    }),
    dispose() {
      endPlaying();
      for (const kind of RESUMING) host.window.removeEventListener(kind, gesture, true);
      host.document.removeEventListener("visibilitychange", back);
      host.window.removeEventListener("pageshow", back);
      if (check !== null) clearTimeout(check);
      if (probe !== null) clearTimeout(probe);
      if (wakeAt !== null) clearTimeout(wakeAt);
      const r = due;
      noMoreDue();
      if (r) take(r);
      const c = current;
      current = null;
      void c?.close().catch(() => undefined);
    },
  };
}
