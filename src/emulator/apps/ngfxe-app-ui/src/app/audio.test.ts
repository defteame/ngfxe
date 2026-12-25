// SPDX-License-Identifier: MPL-2.0
// The page's sound (`./audio.ts`) over a fake AudioContext and a fake browser: each browser's way with the context (the
// module's head), sounds kept whole, and the options the context is made with.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  CHECK_MS,
  LISTEN_MS,
  LOOK_MS,
  QUIET_MS,
  QUIET_WAIT_MS,
  RECHECK_MS,
  REPLACE_GAP_MS,
  RESUME_PENDING_MS,
  RESUMING,
  STALL_MS,
  START_MS,
  SUSPEND_MS,
  WAKES,
  WAKE_MS,
  WATCH_MS,
  browserAudioHost,
  contextOptions,
  pageSound,
  type AudioHost,
} from "./audio";

/** What a fake context's `resume()` does: `ok` runs it (where the browser allows: the autoplay rule wants the person's
 *  activation until it first ran); `wait` waits for `running` as WebKit's refused resume does; `reject`; `never`, a
 *  promise never settled and the context never running. */
type Resume = "ok" | "wait" | "reject" | "never";

/** The browser the fakes live in: the person's activation, the page's visibility, the contexts made. */
interface Browser {
  active: boolean;
  doc: EventTarget & { visibilityState: string };
  win: EventTarget;
  made: FakeContext[];
  /** How the next contexts made resume. */
  resume: Resume;
  /** The browser is Chromium's (`AudioHost.chromium`). */
  chromium: boolean;
}

/** A gain node as the page's sound uses it: its level, set at once. */
class FakeGain {
  readonly gain = {
    value: 1,
    cancelScheduledValues: () => undefined,
    setTargetAtTime: (v: number) => {
      this.gain.value = v;
    },
  };
  connect() {
    return undefined;
  }
  disconnect() {
    return undefined;
  }
}

/** A buffer's source: started, stopped, and ended by the test (`end`) as the browser ends one played through. */
class FakeSource {
  buffer: unknown = null;
  onended: (() => void) | null = null;
  started = false;
  stopped = false;
  connect() {
    return undefined;
  }
  disconnect() {
    return undefined;
  }
  start() {
    this.started = true;
  }
  stop() {
    this.stopped = true;
  }
  end() {
    this.onended?.();
  }
}

class FakeContext extends EventTarget {
  state: string;
  readonly destination = {};
  readonly gains: FakeGain[] = [];
  readonly sources: FakeSource[] = [];
  resumes = 0;
  suspends = 0;
  closes = 0;
  /** Its clock advances while it runs (false: WebKit's running and silent). */
  clockRuns = true;
  /** Its clock starts again at a suspend and a resume (the mend WebKit's reports name). */
  mendedBySuspend = true;
  /** Each time it runs again, its clock stands still this many milliseconds after (null: it runs on) — a resumed clock
   *  that moves a moment and stops. */
  stopsAfter: number | null = null;
  /** Its device takes no sound until this many milliseconds after each time it runs again: it reads `running`, its clock
   *  standing still meanwhile. */
  startsAfter = 0;
  resumeMode: Resume;
  /** Once it ran, the autoplay rule no longer holds it (WebKit drops its gesture restriction then). */
  private ran = false;
  /** Its clock when it last began to run, seconds (a test sets it for a context that has played). */
  base = 0;
  private since = Date.now();
  /** When its clock stands still while it runs (`stopsAfter`). */
  private stopsAt = Infinity;
  private readonly b: Browser;
  /** How loud the phone's output is now, of full scale (its analyser hears it). */
  level = 0;
  /** What `suspend()` does: `ok`; `never`, a promise never settled and the context running on; `reject`; `throw`. */
  suspendMode: "ok" | "never" | "reject" | "throw" = "ok";

  constructor(b: Browser, state: string) {
    super();
    this.b = b;
    this.state = state;
    this.resumeMode = b.resume;
    if (state === "running") this.ran = true;
  }

  get currentTime(): number {
    const runs = this.state === "running" && this.clockRuns;
    const ms = Math.min(Date.now(), this.stopsAt) - this.since - this.startsAfter;
    return this.base + (runs ? Math.max(0, ms) / 1000 : 0);
  }

  become(s: string): void {
    if (s === this.state) return;
    this.base = this.currentTime;
    this.since = Date.now();
    this.stopsAt = s === "running" && this.stopsAfter !== null ? this.since + this.stopsAfter : Infinity;
    this.state = s;
    if (s === "running") this.ran = true;
    this.dispatchEvent(new Event("statechange"));
  }

  /** Its clock stands still from now, the context reading `running` as before: nothing is told. */
  stand(): void {
    this.base = this.currentTime;
    this.since = Date.now();
    this.clockRuns = false;
  }

  resume(): Promise<void> {
    this.resumes++;
    if (this.state === "closed") return Promise.reject(new DOMException("closed", "InvalidStateError"));
    const mode = this.resumeMode;
    if (mode === "reject") return Promise.reject(new DOMException("refused", "InvalidStateError"));
    if (mode === "never") return new Promise(() => undefined);
    if (mode === "ok" && (this.ran || this.b.active)) {
      return Promise.resolve().then(() => {
        this.become("running");
      });
    }
    // refused for now (`wait`, or not allowed yet): the resume waits for running
    return new Promise((ok) => {
      const on = () => {
        if (this.state === "running") {
          this.removeEventListener("statechange", on);
          ok();
        }
      };
      this.addEventListener("statechange", on);
    });
  }

  suspend(): Promise<void> {
    this.suspends++;
    if (this.suspendMode === "throw") throw new DOMException("refused", "InvalidStateError");
    if (this.suspendMode === "reject") return Promise.reject(new DOMException("refused", "InvalidStateError"));
    if (this.suspendMode === "never") return new Promise(() => undefined);
    return Promise.resolve().then(() => {
      if (this.mendedBySuspend) this.clockRuns = true;
      this.become("suspended");
    });
  }

  createGain(): FakeGain {
    const g = new FakeGain();
    this.gains.push(g);
    return g;
  }

  createAnalyser() {
    return {
      fftSize: 2048,
      getFloatTimeDomainData: (d: Float32Array) => {
        d.fill(this.level);
      },
    };
  }

  createBufferSource(): FakeSource {
    const s = new FakeSource();
    this.sources.push(s);
    return s;
  }

  /** A WAV read: as long as its bytes are at 16 kHz, 16 bits. */
  decodeAudioData(data: ArrayBuffer): Promise<{ duration: number }> {
    return Promise.resolve({ duration: data.byteLength / 32_000 });
  }

  close(): Promise<void> {
    this.closes++;
    return Promise.resolve().then(() => {
      this.become("closed");
    });
  }
}

function browser(resume: Resume = "ok"): Browser {
  return {
    active: false,
    doc: Object.assign(new EventTarget(), { visibilityState: "visible" }),
    win: new EventTarget(),
    made: [],
    resume,
    chromium: false,
  };
}

/** The `i`th context the page made. */
function nth(b: Browser, i: number): FakeContext {
  const c = b.made[i];
  if (!c) throw new Error(`no context ${i}`);
  return c;
}

/** The page's sound over `b`, its contexts made in `first` state, and what its listeners were told. */
function sound(b: Browser, first = "suspended") {
  const host: AudioHost = {
    make: () => {
      const c = new FakeContext(b, b.made.length === 0 ? first : "suspended");
      b.made.push(c);
      return c as unknown as AudioContext;
    },
    window: b.win,
    document: b.doc,
    active: () => b.active,
    now: () => Date.now(),
    chromium: b.chromium,
  };
  const s = pageSound(host);
  const told: { context: FakeContext; held: boolean }[] = [];
  s.listen((context, held) => {
    told.push({ context: context as unknown as FakeContext, held });
  });
  return { s, told, last: () => told.at(-1) };
}

/** The person's tap with a finger (its events in order) or a click, the activation theirs from its pointerup. */
async function tap(b: Browser, kinds: readonly string[] = ["pointerdown", "pointerup", "touchend", "click"]) {
  for (const k of kinds) {
    if (k !== "pointerdown") b.active = true;
    b.win.dispatchEvent(new Event(k));
    await settle();
  }
}

/** The page sent to the background and brought back. */
async function hide(b: Browser) {
  b.doc.visibilityState = "hidden";
  b.doc.dispatchEvent(new Event("visibilitychange"));
  await settle();
}
async function show(b: Browser) {
  b.doc.visibilityState = "visible";
  b.doc.dispatchEvent(new Event("visibilitychange"));
  await settle();
}

/** Lets the promises' reactions run. */
async function settle() {
  for (let i = 0; i < 5; i++) await Promise.resolve();
}

/** The fake clock moved on, the reactions run as it goes. */
async function after(ms: number) {
  await vi.advanceTimersByTimeAsync(ms);
  await settle();
}

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("the page's AudioContext as the browser makes it", () => {
  it("has the browser's interactive latency, as every page has it, unless the test drivers ask for a hint", () => {
    expect(contextOptions()).toEqual({ latencyHint: "interactive" });
    expect(contextOptions(null)).toEqual({ latencyHint: "interactive" });
    // the queue-off measurement's stand-in alone: a larger output buffer on this host
    expect(contextOptions(0.04)).toEqual({ latencyHint: 0.04 });
    const made: unknown[] = [];
    // a stand-in the browser's `new AudioContext(options)` makes, keeping its options
    function FakeContext(options: unknown) {
      made.push(options);
    }
    vi.stubGlobal("AudioContext", FakeContext);
    try {
      browserAudioHost().make();
      browserAudioHost(() => null).make();
      browserAudioHost(() => 0.04).make();
    } finally {
      vi.unstubAllGlobals();
    }
    expect(made).toEqual([{ latencyHint: "interactive" }, { latencyHint: "interactive" }, { latencyHint: 0.04 }]);
  });
});

describe("the page's sound", () => {
  it("makes its context at the first ask, resumes it, and gives the same one after", async () => {
    const b = browser();
    b.active = true;
    const { s, last } = sound(b);
    const c = s.context();
    expect(b.made).toHaveLength(1);
    expect(last()).toEqual({ context: c, held: true });
    await settle();
    expect(b.made[0]?.state).toBe("running");
    expect(last()).toEqual({ context: c, held: false });
    expect(s.context()).toBe(c);
    expect(b.made).toHaveLength(1);
    expect(s.debug()).toEqual({
      state: "running",
      held: false,
      stalled: false,
      made: 1,
      replaced: 0,
      replacedFor: null,
      playing: false,
      out: null,
    });
  });

  it("gives null where the browser makes no context, and tells nobody", () => {
    const b = browser();
    const told: unknown[] = [];
    const s = pageSound({
      make: () => {
        throw new Error("no Web Audio");
      },
      window: b.win,
      document: b.doc,
      active: () => true,
      now: () => Date.now(),
      chromium: false,
    });
    s.listen((c) => told.push(c));
    expect(s.context()).toBeNull();
    expect(told).toEqual([]);
  });

  it("leaves a desktop browser's running context alone: at every gesture, hidden and back, nothing resumed or made", async () => {
    const b = browser();
    const { s, told } = sound(b, "running");
    s.context();
    const c = b.made[0];
    for (let i = 0; i < 3; i++) {
      await tap(b, RESUMING);
      await after(CHECK_MS + RECHECK_MS + 50);
      await hide(b);
      await after(5000);
      await show(b);
      await after(STALL_MS + 50);
    }
    expect(c?.resumes).toBe(0);
    expect(c?.suspends).toBe(0);
    expect(c?.closes).toBe(0);
    expect(b.made).toHaveLength(1);
    expect(told.every((t) => !t.held)).toBe(true);
    expect(s.debug().replaced).toBe(0);
  });

  it("holds the autoplay rule's suspended context until the first gesture, which resumes it", async () => {
    const b = browser();
    const { s, last } = sound(b);
    s.context();
    await after(1000);
    const c = b.made[0];
    expect(c?.state).toBe("suspended");
    expect(last()?.held).toBe(true);
    await tap(b);
    await after(CHECK_MS + RECHECK_MS + 50);
    expect(c?.state).toBe("running");
    expect(last()).toEqual({ context: c, held: false });
    expect(b.made).toHaveLength(1);
  });

  it("does not replace a context a finger still holds back (no activation yet), and its lift resumes it", async () => {
    const b = browser();
    const { s } = sound(b);
    s.context();
    b.win.dispatchEvent(new Event("pointerdown"));
    await after(CHECK_MS + RECHECK_MS + 500);
    expect(b.made).toHaveLength(1);
    await tap(b, ["pointerup", "touchend"]);
    await after(CHECK_MS + 50);
    expect(b.made[0]?.state).toBe("running");
    expect(b.made).toHaveLength(1);
  });

  it("resumes every state but running and closed at a gesture: a non-standard one too", async () => {
    for (const state of ["suspended", "interrupted", "something-new"]) {
      const b = browser();
      b.active = true;
      const { s } = sound(b, "running");
      s.context();
      const c = b.made[0];
      c?.become(state);
      await settle();
      await tap(b, ["click"]);
      await after(CHECK_MS + 50);
      expect(c?.state, state).toBe("running");
      expect(b.made, state).toHaveLength(1);
    }
  });

  describe("on iOS (WebKit's interruption, as its source and its reports have it)", () => {
    /** A context playing, then interrupted as the page goes to the background (WebKit's statechange). */
    async function playingThenInterrupted(resume: Resume = "ok") {
      const b = browser("ok");
      b.active = true;
      const t = sound(b);
      t.s.context();
      await after(1000);
      b.active = false;
      const c = nth(b, 0);
      expect(c.state).toBe("running");
      // from now on, its resume as the case has it
      c.resumeMode = resume;
      b.resume = resume;
      await hide(b);
      c.become("interrupted");
      await settle();
      return { b, c, ...t };
    }

    it("holds the sign while interrupted, and lets it go as the interruption's end runs the context again", async () => {
      const { b, c, last } = await playingThenInterrupted("wait");
      expect(last()).toEqual({ context: c, held: true });
      await show(b);
      // the resume at the return: refused while the interruption lasts, it waits
      expect(c.resumes).toBeGreaterThan(1);
      c.become("running");
      await after(STALL_MS + 50);
      expect(last()).toEqual({ context: c, held: false });
      expect(b.made).toHaveLength(1);
    });

    it("resumes at once a context the interruption's end leaves suspended, the page in front: no tap needed", async () => {
      const { b, c, last } = await playingThenInterrupted("ok");
      c.resumeMode = "wait";
      await show(b);
      c.resumeMode = "ok";
      const before = c.resumes;
      c.become("suspended");
      await settle();
      expect(c.resumes).toBe(before + 1);
      expect(c.state).toBe("running");
      expect(last()).toEqual({ context: c, held: false });
      expect(b.made).toHaveLength(1);
    });

    it("resumes at the return where the browser allows it outside a gesture", async () => {
      const { b, c, last } = await playingThenInterrupted("ok");
      await show(b);
      expect(c.state).toBe("running");
      expect(last()?.held).toBe(false);
    });

    it("left interrupted after the return, the next tap resumes it — the context the page had", async () => {
      const { b, c, last } = await playingThenInterrupted("wait");
      await show(b);
      await after(2000);
      expect(c.state).toBe("interrupted");
      expect(last()?.held).toBe(true);
      // the tap: WebKit lets this resume through
      c.resumeMode = "ok";
      await tap(b);
      await after(CHECK_MS + RECHECK_MS + 50);
      expect(c.state).toBe("running");
      expect(last()).toEqual({ context: c, held: false });
      expect(b.made).toHaveLength(1);
    });

    it("left interrupted, a tap whose resume runs the clock a moment and stands it still: replaced on that tap, and heard", async () => {
      const { b, c, s, last } = await playingThenInterrupted("wait");
      b.resume = "ok";
      await show(b);
      await after(2000);
      expect(c.state).toBe("interrupted");
      c.resumeMode = "ok";
      c.stopsAfter = 20;
      await tap(b);
      expect(c.state).toBe("running");
      // its clock moved since the tap, and stands still: judged by its last move, not from the tap
      await after(CHECK_MS + 10);
      expect(b.made).toHaveLength(1);
      await after(LOOK_MS);
      expect(b.made).toHaveLength(2);
      const n = nth(b, 1);
      expect(c.closes).toBe(1);
      expect(n.state).toBe("running");
      expect(last()).toEqual({ context: n, held: false });
      expect(s.context()).toBe(n);
      expect(s.debug()).toMatchObject({
        made: 2,
        replaced: 1,
        replacedFor: "resume-still",
        held: false,
        stalled: false,
      });
      // heard: the new context's clock moves on
      const t = n.currentTime;
      await after(100);
      expect(n.currentTime).toBeGreaterThan(t);
    });

    it("left interrupted, a tap whose resume runs the clock on: the context kept", async () => {
      const { b, c, s, last } = await playingThenInterrupted("wait");
      b.resume = "ok";
      await show(b);
      await after(2000);
      c.resumeMode = "ok";
      await tap(b);
      await after(CHECK_MS + STALL_MS + RECHECK_MS);
      expect(c.state).toBe("running");
      expect(c.closes).toBe(0);
      expect(b.made).toHaveLength(1);
      expect(last()).toEqual({ context: c, held: false });
      expect(s.debug()).toMatchObject({ made: 1, replaced: 0, replacedFor: null, stalled: false });
    });

    it("left interrupted, a resumed clock standing still once the tap's activation is gone: held, and replaced at the next tap", async () => {
      const { b, c, s, last } = await playingThenInterrupted("wait");
      b.resume = "ok";
      await show(b);
      await after(2000);
      c.resumeMode = "ok";
      c.stopsAfter = 20;
      await tap(b);
      b.active = false;
      await after(CHECK_MS + STALL_MS + 10);
      expect(b.made).toHaveLength(1);
      expect(c.state).toBe("running");
      expect(last()).toEqual({ context: c, held: true });
      expect(s.debug()).toMatchObject({ stalled: true, replaced: 0 });
      // known to stand still: replaced as the tap comes
      await tap(b);
      expect(b.made).toHaveLength(2);
      expect(c.closes).toBe(1);
      expect(last()).toEqual({ context: nth(b, 1), held: false });
      expect(s.debug()).toMatchObject({ replaced: 1, replacedFor: "clock-still", held: false });
      await after(CHECK_MS + RECHECK_MS);
      expect(b.made).toHaveLength(2);
    });

    for (const mode of ["never", "reject"] as const) {
      it(`replaces inside the tap a context that cannot come back (its resume ${mode === "never" ? "never answered" : "rejected"})`, async () => {
        const { b, c, s, last } = await playingThenInterrupted(mode);
        b.resume = "ok";
        await show(b);
        await tap(b);
        expect(b.made).toHaveLength(1);
        await after(CHECK_MS);
        expect(b.made).toHaveLength(2);
        const n = nth(b, 1);
        expect(s.context()).toBe(n);
        expect(c.closes).toBe(1);
        expect(n.state).toBe("running");
        expect(last()).toEqual({ context: n, held: false });
        expect(s.debug()).toMatchObject({ made: 2, replaced: 1, replacedFor: "not-running", held: false });
        // the old one's closing is no news
        expect(c.state).toBe("closed");
        expect(last()?.context).toBe(n);
      });
    }

    it("a context running silent after the return (its clock stopped): held, suspended and resumed once, which mends it", async () => {
      const { b, c, last } = await playingThenInterrupted("ok");
      c.clockRuns = false;
      c.become("running");
      await show(b);
      await after(STALL_MS + 10);
      expect(c.suspends).toBe(1);
      await after(STALL_MS + 10);
      expect(c.state).toBe("running");
      expect(c.clockRuns).toBe(true);
      expect(last()).toEqual({ context: c, held: false });
      expect(b.made).toHaveLength(1);
    });

    it("a context running silent that the suspend and resume do not mend: held, and replaced at the next tap", async () => {
      const { b, c, s, told, last } = await playingThenInterrupted("ok");
      c.mendedBySuspend = false;
      c.clockRuns = false;
      c.become("running");
      await show(b);
      await after(3 * STALL_MS);
      // mended once only, and held
      expect(c.suspends).toBe(1);
      expect(c.state).toBe("running");
      expect(last()).toEqual({ context: c, held: true });
      expect(s.debug().stalled).toBe(true);
      expect(told.some((t) => t.context === c && t.held)).toBe(true);
      await tap(b);
      expect(b.made).toHaveLength(2);
      expect(c.closes).toBe(1);
      expect(last()).toEqual({ context: b.made[1], held: false });
      expect(s.debug().replacedFor).toBe("clock-still");
    });

    it("a clock that moves a moment after the return and stands still: held, however late it stops within the watch", async () => {
      for (const ms of [20, STALL_MS - 10, STALL_MS + 10, 1500]) {
        const { b, c, s, last } = await playingThenInterrupted("ok");
        c.mendedBySuspend = false;
        c.stopsAfter = ms;
        await show(b);
        expect(c.state, String(ms)).toBe("running");
        await after(ms + 2 * STALL_MS + 2 * LOOK_MS);
        // suspended and resumed once, which runs it as long again
        expect(c.suspends, String(ms)).toBe(1);
        await after(ms + STALL_MS + 2 * LOOK_MS);
        expect(last(), String(ms)).toEqual({ context: c, held: true });
        expect(s.debug(), String(ms)).toMatchObject({ stalled: true, replaced: 0 });
        s.dispose();
      }
    });

    it("lets the hold go by itself where the clock moves again, no tap needed", async () => {
      const { b, c, s, told, last } = await playingThenInterrupted("ok");
      c.mendedBySuspend = false;
      c.clockRuns = false;
      c.become("running");
      await show(b);
      await after(2 * STALL_MS + 2 * LOOK_MS);
      expect(last()?.held).toBe(true);
      const from = told.length;
      await after(1000);
      // the hold does not come and go meanwhile
      expect(told).toHaveLength(from);
      c.become("suspended");
      c.clockRuns = true;
      c.become("running");
      await after(LOOK_MS);
      expect(last()).toEqual({ context: c, held: false });
      expect(s.debug()).toMatchObject({ made: 1, stalled: false });
    });

    it("spaces its replacements: a call that refuses every new context is not answered with one a tap", async () => {
      const { b, s } = await playingThenInterrupted("never");
      b.resume = "never";
      await show(b);
      await tap(b);
      await after(CHECK_MS);
      expect(s.debug().made).toBe(2);
      await tap(b);
      await after(CHECK_MS + RECHECK_MS);
      expect(s.debug().made).toBe(2);
      await after(REPLACE_GAP_MS);
      await tap(b);
      await after(CHECK_MS);
      expect(s.debug().made).toBe(3);
    });

    it("leaves the check of a tap to the page's next return when it was hidden meanwhile", async () => {
      const { b, s } = await playingThenInterrupted("never");
      await show(b);
      await tap(b);
      await hide(b);
      await after(CHECK_MS + RECHECK_MS);
      expect(s.debug().made).toBe(1);
    });
  });

  describe("a sound kept whole", () => {
    /** A WAV of `seconds` (its bytes, as the fake reads them). */
    const wav = (seconds: number) => new Blob([new Uint8Array(seconds * 32_000)]);

    /** The page's sound with its context running and the phone's output on it. */
    function playingPage() {
      const b = browser();
      b.active = true;
      const t = sound(b, "running");
      const c = t.s.context() as unknown as FakeContext;
      const out = t.s.output(c as unknown as AudioContext) as unknown as FakeGain;
      return { b, c, out, ...t };
    }

    it("plays through the page's context, the phone's own output lowered meanwhile and raised once it ends", async () => {
      const { c, out, s } = playingPage();
      expect(out.gain.value).toBe(1);
      const p = await s.play(wav(2));
      expect(p.seconds).toBe(2);
      expect(c.sources).toHaveLength(1);
      expect(c.sources[0]?.started).toBe(true);
      expect(out.gain.value).toBe(0);
      expect(s.debug()).toMatchObject({ playing: true, out: 0 });
      c.sources[0]?.end();
      await p.ended;
      expect(out.gain.value).toBe(1);
      expect(s.debug()).toMatchObject({ playing: false, out: 1 });
    });

    it("plays one at a time: a new one stops the one before, the output kept low until the last ends", async () => {
      const { c, out, s } = playingPage();
      const first = await s.play(wav(3));
      const second = await s.play(wav(1));
      await first.ended;
      expect(c.sources[0]?.stopped).toBe(true);
      expect(c.sources[1]?.started).toBe(true);
      expect(out.gain.value).toBe(0);
      second.stop();
      await second.ended;
      expect(c.sources[1]?.stopped).toBe(true);
      expect(out.gain.value).toBe(1);
      // a stop after its end does nothing
      first.stop();
      expect(s.debug().playing).toBe(false);
    });

    it("lets a sound read late go when another was asked for meanwhile", async () => {
      const { c, s } = playingPage();
      const [a, b2] = await Promise.all([s.play(wav(2)), s.play(wav(1))]);
      await a.ended;
      expect(c.sources).toHaveLength(1);
      expect(b2.seconds).toBe(1);
      expect(s.debug().playing).toBe(true);
    });

    it("goes with the page's sound: removed whole, it stops", async () => {
      const { c, s } = playingPage();
      const p = await s.play(wav(2));
      s.dispose();
      await p.ended;
      expect(c.sources[0]?.stopped).toBe(true);
    });

    it("plays on a context the browser holds back, resumed inside the person's click", async () => {
      const b = browser();
      const { s } = sound(b);
      s.context();
      await settle();
      const c = nth(b, 0);
      expect(c.state).toBe("suspended");
      // the click that presses Play
      b.active = true;
      const p = await s.play(wav(1));
      expect(c.state).toBe("running");
      expect(c.sources[0]?.started).toBe(true);
      expect(p.seconds).toBe(1);
    });

    it("refuses where the browser makes no context", async () => {
      const b = browser();
      const s = pageSound({
        make: () => {
          throw new Error("no Web Audio");
        },
        window: b.win,
        document: b.doc,
        active: () => true,
        now: () => Date.now(),
        chromium: false,
      });
      await expect(s.play(wav(1))).rejects.toThrow(/no sound/);
    });
  });

  describe("in Chromium (its audio device slow to start on a loaded host)", () => {
    /** The autoplay rule's suspended context in Chromium, its resume as `answer` has it. */
    function chromium(answer: (c: FakeContext) => Promise<void>) {
      const b = browser();
      b.chromium = true;
      const t = sound(b);
      t.s.context();
      const c = nth(b, 0);
      c.resume = () => {
        c.resumes++;
        return answer(c);
      };
      return { b, c, ...t };
    }
    /** A resume Chromium answers `ms` after it is asked, the context running then. */
    const slow = (ms: number) => (c: FakeContext) =>
      new Promise<void>((ok) => {
        setTimeout(() => {
          c.become("running");
          ok();
        }, ms);
      });

    for (const ms of [450, 1200]) {
      it(`waits for a resume answered in ${String(ms)} ms: the sound back in the same context`, async () => {
        const { b, c, s, last } = chromium(slow(ms));
        await tap(b);
        await after(CHECK_MS + 10);
        expect(b.made).toHaveLength(1);
        await after(ms + RECHECK_MS + 50);
        expect(c.state).toBe("running");
        expect(b.made).toHaveLength(1);
        expect(s.debug()).toMatchObject({ made: 1, replaced: 0, held: false });
        expect(last()).toEqual({ context: c, held: false });
        await after(RESUME_PENDING_MS);
        expect(b.made).toHaveLength(1);
      });
    }

    it("waits for a slow resume out of an interruption, then judges the clock from there: standing still, replaced on the tap", async () => {
      const b = browser("ok");
      b.chromium = true;
      b.active = true;
      const { s } = sound(b);
      s.context();
      await after(1000);
      b.active = false;
      const c = nth(b, 0);
      c.become("interrupted");
      await settle();
      // the tap lets the resume through: the context reads suspended until its device starts, 450 ms on, and then its
      // clock runs 20 ms and stands still
      c.stopsAfter = 20;
      c.resume = () => {
        c.resumes++;
        c.become("suspended");
        return slow(450)(c);
      };
      await tap(b);
      await after(450 + 10);
      expect(c.state).toBe("running");
      expect(b.made).toHaveLength(1);
      await after(STALL_MS + RECHECK_MS);
      expect(b.made).toHaveLength(2);
      expect(c.closes).toBe(1);
      expect(s.debug()).toMatchObject({ made: 2, replaced: 1, replacedFor: "resume-still", held: false });
    });

    it("replaces on the tap a clock that moved between the check's readings and then stood still", async () => {
      // as recorded: the resume answered 1167 ms after the tap, the clock moving for 50 ms more. The tap's check looks
      // each 200 ms, at 1200 ms while it moves; a second reading 400 ms after that one differs from it
      const b = browser("ok");
      b.chromium = true;
      b.active = true;
      const { s, last } = sound(b);
      s.context();
      await after(1000);
      const c = nth(b, 0);
      c.become("interrupted");
      await settle();
      c.stopsAfter = 50;
      c.resume = () => {
        c.resumes++;
        c.become("suspended");
        return slow(1167)(c);
      };
      await tap(b);
      await after(1167 + 50 + STALL_MS + 2 * LOOK_MS);
      expect(b.made).toHaveLength(2);
      expect(c.closes).toBe(1);
      expect(last()).toEqual({ context: nth(b, 1), held: false });
      expect(s.debug()).toMatchObject({ made: 2, replaced: 1, replacedFor: "resume-still", held: false });
    });

    it("replaces at the bound a suspended context whose resume is never answered", async () => {
      const { b, c, s, last } = chromium(() => new Promise<void>(() => undefined));
      await tap(b);
      await after(CHECK_MS + 10);
      expect(b.made).toHaveLength(1);
      await after(RESUME_PENDING_MS - CHECK_MS - 60);
      expect(b.made).toHaveLength(1);
      await after(100);
      expect(b.made).toHaveLength(2);
      expect(c.closes).toBe(1);
      expect(s.debug()).toMatchObject({ made: 2, replaced: 1 });
      expect(last()?.context).toBe(nth(b, 1));
    });

    it("replaces at once a suspended context whose resume, waited for, is rejected: not at the bound", async () => {
      const { b, c } = chromium(
        () =>
          new Promise<void>((_, no) => {
            setTimeout(() => {
              no(new DOMException("refused", "NotAllowedError"));
            }, 1000);
          }),
      );
      await tap(b);
      await after(CHECK_MS + 10);
      expect(b.made).toHaveLength(1);
      // the rejection, a second after the tap: the replacement with it
      await after(1000 - CHECK_MS);
      expect(b.made).toHaveLength(2);
      expect(c.closes).toBe(1);
    });

    it("replaces at the gesture's check, as before, a context WebKit's way refuses: interrupted, its resume waiting", async () => {
      const b = browser("ok");
      b.chromium = true;
      b.active = true;
      const { s } = sound(b);
      s.context();
      await settle();
      b.active = false;
      const c = nth(b, 0);
      c.resumeMode = "wait";
      c.become("interrupted");
      await settle();
      await tap(b);
      await after(CHECK_MS);
      expect(b.made).toHaveLength(2);
      expect(c.closes).toBe(1);
    });

    it("replaces at the gesture's check, as before, a running context whose clock stands still", async () => {
      const b = browser("ok");
      b.chromium = true;
      b.active = true;
      const { s } = sound(b);
      s.context();
      await after(1000 + WATCH_MS);
      const c = nth(b, 0);
      c.stand();
      await tap(b);
      await after(CHECK_MS + RECHECK_MS);
      expect(b.made).toHaveLength(2);
    });

    it("leaves another browser's suspended context, its resume not answered, to the gesture's check as before", async () => {
      const b = browser();
      const { s } = sound(b);
      s.context();
      const c = nth(b, 0);
      c.resume = () => {
        c.resumes++;
        return new Promise<void>(() => undefined);
      };
      await tap(b);
      await after(CHECK_MS);
      expect(b.made).toHaveLength(2);
    });
  });

  describe("on an output slow to start (a virtual one, a headset that must wake): running, its clock at 0", () => {
    /** A new context let through by the person's click, its device taking sound `ms` after it runs. */
    function late(ms: number) {
      const b = browser();
      b.chromium = true;
      b.active = true;
      const t = sound(b);
      const c = t.s.context() as unknown as FakeContext;
      c.startsAfter = ms;
      return { b, c, ...t };
    }

    for (const ms of [1000, 1700, START_MS - 200]) {
      it(`leaves a clock that starts ${String(ms)} ms late alone: never suspended, held or replaced`, async () => {
        const { b, c, s, told } = late(ms);
        await settle();
        expect(c.state).toBe("running");
        const from = told.length;
        await after(ms + 50);
        await after(WATCH_MS + STALL_MS);
        expect(c.suspends).toBe(0);
        expect(b.made).toHaveLength(1);
        expect(told.slice(from)).toEqual([]);
        expect(s.debug()).toMatchObject({ state: "running", held: false, stalled: false, replaced: 0 });
        expect(c.currentTime).toBeGreaterThan(1);
      });
    }

    it("does not replace it at the person's taps meanwhile, nor on a return of the page", async () => {
      const { b, c, s } = late(1700);
      await settle();
      for (let i = 0; i < 3; i++) {
        await tap(b);
        await after(500);
      }
      await hide(b);
      await show(b);
      await after(1000);
      expect(b.made).toHaveLength(1);
      expect(c.suspends).toBe(0);
      expect(s.debug()).toMatchObject({ held: false, stalled: false });
    });

    it("counts a first buffer taken before the device runs as not started yet", async () => {
      const { b, c, s } = late(1500);
      // 11 ms played at once, then nothing for 1.5 s
      c.base = 0.011;
      await after(1400);
      expect(c.suspends).toBe(0);
      expect(s.debug().stalled).toBe(false);
      await after(1000);
      expect(b.made).toHaveLength(1);
      expect(c.suspends).toBe(0);
    });

    it("leaves a new context that replaced a dead one its time to start too", async () => {
      const b = browser();
      b.active = true;
      const { s } = sound(b);
      s.context();
      await after(1000);
      const old = nth(b, 0);
      old.resumeMode = "never";
      old.become("interrupted");
      await tap(b);
      await after(CHECK_MS);
      expect(b.made).toHaveLength(2);
      const c = nth(b, 1);
      c.startsAfter = 1700;
      await after(REPLACE_GAP_MS + 1000);
      expect(c.suspends).toBe(0);
      expect(b.made).toHaveLength(2);
      expect(s.debug()).toMatchObject({ state: "running", held: false });
    });

    it("holds the sound of a clock that never starts, and starts it again by itself never", async () => {
      const { b, c, told, last } = late(Infinity);
      await after(START_MS - 2 * LOOK_MS);
      expect(last()?.held).toBe(false);
      await after(4 * LOOK_MS);
      expect(last()).toEqual({ context: c, held: true });
      const from = told.length;
      await after(120_000);
      expect(c.suspends).toBe(0);
      expect(b.made).toHaveLength(1);
      expect(told).toHaveLength(from);
    });

    it("lets the hold of one that needs longer than its time go as it starts", async () => {
      const { b, c, s, last } = late(START_MS + 7000);
      await after(START_MS + 6000);
      expect(last()).toEqual({ context: c, held: true });
      await after(1000 + 2 * LOOK_MS);
      expect(last()).toEqual({ context: c, held: false });
      expect(c.suspends).toBe(0);
      expect(b.made).toHaveLength(1);
      expect(s.debug()).toMatchObject({ stalled: false, replaced: 0 });
    });

    it("replaces a held one as the tap comes, not after a check, and gives the new one its own time", async () => {
      const { b, c, s, last } = late(Infinity);
      await after(START_MS + LOOK_MS);
      expect(last()?.held).toBe(true);
      await tap(b);
      expect(b.made).toHaveLength(2);
      expect(c.closes).toBe(1);
      expect(s.debug()).toMatchObject({ replaced: 1, replacedFor: "clock-still", held: false });
      const n = nth(b, 1);
      n.startsAfter = Infinity;
      // its taps meanwhile change nothing, however many
      for (let i = 0; i < 8; i++) {
        await after(500);
        await tap(b);
      }
      expect(b.made).toHaveLength(2);
      expect(last()).toEqual({ context: n, held: false });
      await after(START_MS - 4000 + LOOK_MS);
      expect(last()).toEqual({ context: n, held: true });
      await tap(b);
      expect(b.made).toHaveLength(3);
    });

    it("tells it from a clock that ran and stopped, which is held within the usual time", async () => {
      const { b, c, last } = late(0);
      await after(1000 + WATCH_MS);
      c.mendedBySuspend = false;
      c.stand();
      await hide(b);
      await show(b);
      await after(STALL_MS + LOOK_MS);
      expect(c.suspends).toBe(1);
      expect(last()).toEqual({ context: c, held: true });
    });
  });

  describe("a rest: suspended once at a quiet moment, and resumed", () => {
    /** A page whose sound has played a while, the phone's output at `level`, and what became of the turn. */
    async function playing(level = 0) {
      const b = browser();
      b.active = true;
      const { s, told } = sound(b);
      s.context();
      await settle();
      const c = nth(b, 0);
      s.output(c as unknown as AudioContext);
      await after(WATCH_MS + 1000);
      c.level = level;
      told.length = 0;
      /** The context's state each time the turn ran. */
      const turns: string[] = [];
      const turn = () => {
        turns.push(b.made.at(-1)?.state ?? "none");
      };
      return { b, s, c, told, turns, turn };
    }

    it("comes once it has been quiet a moment: the turn while it stands suspended, no hold said, the sound on after", async () => {
      const { s, c, told, turns, turn } = await playing();
      s.rest(turn);
      await after(QUIET_MS);
      expect(turns).toEqual([]);
      await after(2 * LISTEN_MS);
      expect(turns).toEqual(["suspended"]);
      expect(c.state).toBe("running");
      await after(WATCH_MS + WAKES * WAKE_MS);
      expect([c.suspends, c.resumes]).toEqual([1, 2]);
      expect(turns).toHaveLength(1);
      expect(told.some((t) => t.held)).toBe(false);
    });

    it("waits for the sound the phone is playing to end, and comes in the end where none does", async () => {
      const { s, c, turns, turn } = await playing(0.2);
      s.rest(turn);
      await after(2000);
      expect(c.suspends).toBe(0);
      c.level = 0;
      await after(QUIET_MS + 2 * LISTEN_MS);
      expect([c.suspends, turns.length]).toEqual([1, 1]);
      await after(WATCH_MS + 1000);
      // a second one, the phone never quiet
      c.level = 0.2;
      s.rest(turn);
      await after(QUIET_WAIT_MS - LISTEN_MS);
      expect(c.suspends).toBe(1);
      await after(2 * LISTEN_MS);
      expect([c.suspends, turns.length]).toEqual([2, 2]);
      expect(c.state).toBe("running");
    });

    it("waits for a sound kept whole to end", async () => {
      const { s, c, turns, turn } = await playing();
      await s.play(new Blob([new Uint8Array(32_000)]));
      s.rest(turn);
      await after(2000);
      expect(turns).toEqual([]);
      c.sources[0]?.end();
      await after(QUIET_MS + 3 * LISTEN_MS);
      expect(turns).toHaveLength(1);
    });

    it("called off, never comes; called off while it suspends, the sound still goes on", async () => {
      const { s, c, turns, turn } = await playing();
      const off = s.rest(turn);
      await after(QUIET_MS);
      off();
      await after(QUIET_WAIT_MS * 2);
      expect([c.suspends, turns.length]).toEqual([0, 0]);
      c.suspendMode = "never";
      const off2 = s.rest(turn);
      await after(QUIET_MS + 2 * LISTEN_MS);
      expect(c.suspends).toBe(1);
      off2();
      await after(SUSPEND_MS);
      expect(turns).toEqual([]);
      expect(c.state).toBe("running");
    });

    it("never while the page is hidden, nor beside the watch after its return", async () => {
      const { b, s, c, turns, turn } = await playing();
      s.rest(turn);
      await hide(b);
      c.become("interrupted");
      await after(QUIET_WAIT_MS * 2);
      expect([c.suspends, turns.length]).toEqual([0, 0]);
      await show(b);
      await after(WATCH_MS - LOOK_MS);
      expect(c.state).toBe("running");
      expect([c.suspends, turns.length]).toEqual([0, 0]);
      await after(QUIET_MS + 4 * LISTEN_MS);
      expect([c.suspends, turns.length]).toEqual([1, 1]);
      expect(c.state).toBe("running");
      expect(b.made).toHaveLength(1);
    });

    it("never beside a tap's check, and a tap during it replaces nothing", async () => {
      const { b, s, c, turns, turn } = await playing(0.2);
      s.rest(turn);
      await after(QUIET_WAIT_MS - LISTEN_MS);
      await tap(b);
      await after(CHECK_MS - LISTEN_MS);
      expect(c.suspends).toBe(0);
      c.suspendMode = "never";
      await after(3 * LISTEN_MS);
      expect(c.suspends).toBe(1);
      await tap(b);
      await after(SUSPEND_MS + CHECK_MS + RECHECK_MS);
      expect(turns).toHaveLength(1);
      expect(b.made).toHaveLength(1);
      expect(c.state).toBe("running");
    });

    it("a tap while it resumes slowly waits for it: the context kept", async () => {
      const { b, s, c, told, turns, turn } = await playing();
      c.resumeMode = "wait";
      s.rest(turn);
      await after(QUIET_MS + LISTEN_MS);
      expect([turns.length, c.state]).toEqual([1, "suspended"]);
      await tap(b);
      await after(CHECK_MS + 10);
      c.become("running");
      await after(WATCH_MS + 1000);
      expect(b.made).toHaveLength(1);
      expect(told.some((t) => t.held)).toBe(false);
    });

    it("waits on with the context that replaced the one it was asked for", async () => {
      const { b, s, c, turns, turn } = await playing(0.2);
      s.rest(turn);
      c.mendedBySuspend = false;
      c.stand();
      await hide(b);
      await show(b);
      await after(STALL_MS + 2 * LOOK_MS);
      await tap(b);
      expect(b.made).toHaveLength(2);
      const suspends = c.suspends;
      expect(turns).toEqual([]);
      await after(WATCH_MS + QUIET_MS + 4 * LISTEN_MS);
      expect(turns).toEqual(["suspended"]);
      expect([c.suspends, nth(b, 1).suspends, nth(b, 1).state]).toEqual([suspends, 1, "running"]);
    });

    for (const mode of ["never", "reject", "throw"] as const) {
      it(`goes on where the browser does not suspend it (${mode}): the turn all the same, the sound on`, async () => {
        const { b, s, c, told, turns, turn } = await playing();
        c.suspendMode = mode;
        s.rest(turn);
        await after(QUIET_MS + 2 * LISTEN_MS + SUSPEND_MS);
        expect(turns).toEqual(["running"]);
        await after(WATCH_MS + WAKES * WAKE_MS);
        expect(c.state).toBe("running");
        expect(told.some((t) => t.held)).toBe(false);
        expect(b.made).toHaveLength(1);
      });
    }

    it("resumes where the turn throws", async () => {
      const { s, c } = await playing();
      s.rest(() => {
        throw new Error("the browser's");
      });
      await after(QUIET_MS + 2 * LISTEN_MS);
      expect([c.suspends, c.state]).toEqual([1, "running"]);
    });

    it("asks again where the resume does not come, the hold said meanwhile; the person's tap replaces it", async () => {
      const { b, s, c, last } = await (async () => {
        const p = await playing();
        return { ...p, last: () => p.told.at(-1) };
      })();
      c.resumeMode = "never";
      s.rest(() => undefined);
      await after(QUIET_MS + 2 * LISTEN_MS + WAKE_MS);
      expect(c.state).toBe("suspended");
      expect(last()).toEqual({ context: c, held: true });
      const asked = c.resumes;
      await after(WAKE_MS);
      expect(c.resumes).toBeGreaterThan(asked);
      c.resumeMode = "ok";
      await after(WAKE_MS);
      expect(last()).toEqual({ context: c, held: false });
      // and never: the tap's
      await after(WATCH_MS + WAKES * WAKE_MS);
      c.resumeMode = "never";
      s.rest(() => undefined);
      await after(QUIET_MS + 2 * LISTEN_MS + (WAKES + 1) * WAKE_MS);
      await tap(b);
      await after(CHECK_MS + RECHECK_MS);
      expect(b.made).toHaveLength(2);
      expect(last()).toEqual({ context: nth(b, 1), held: false });
    });

    it("removed whole while it waits: the turn runs, so that nothing stays as it was for it", async () => {
      const { s, turns, turn } = await playing(0.2);
      s.rest(turn);
      s.dispose();
      expect(turns).toHaveLength(1);
      await after(QUIET_WAIT_MS * 2);
      expect(turns).toHaveLength(1);
    });
  });

  it("is removed whole: its listeners gone, its context closed", async () => {
    const b = browser();
    b.active = true;
    const { s } = sound(b);
    s.context();
    await settle();
    const c = nth(b, 0);
    s.dispose();
    await settle();
    expect(c.state).toBe("closed");
    c.state = "suspended";
    const before = c.resumes;
    await tap(b);
    await show(b);
    await after(CHECK_MS + RECHECK_MS + STALL_MS);
    expect(c.resumes).toBe(before);
    expect(b.made).toHaveLength(1);
  });
});
