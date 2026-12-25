// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it, vi } from "vitest";
import { createStore, type StoreApi } from "zustand/vanilla";

import { Buzz, BUZZ, LEVEL, type BuzzGraph } from "../core/buzz";
import { createMockCore } from "../core/mock";
import { NO_FEEL, type Feel, type Haptics } from "../core/haptics";
import type { Core, VibraAhead, VibraHeard } from "../core/types";
import { fakeDeps, running, runningStore, started, until } from "../test/harness";
import {
  BUZZ_KEY,
  BUZZ_LEVEL_KEY,
  HAPTICS_KEY,
  VIBRA_LOOK_KEY,
  VIBRATE_KEY,
  buzzLevelOf,
  followVibra,
  vibraRuns,
  vibraShows,
} from "./feel";
import type { AppState } from "./state";
import { createAppStore } from "./store";

const ANDROID: Feel = { tick: "vibrate", vibra: true };
const IPHONE: Feel = { tick: "tap", vibra: false };

/** A demo phone running on a device that can do what `feel` says; `core` its core (the demo's own by default). */
const phone = (feel: Feel, core: Core = createMockCore({ tickMs: 20 })) =>
  runningStore("dies/ab12-0100/r3/final.nor", { core, feel });

/** The demo's core with its vibra carried by a sound the test plays: `hear` says each state, as the core's
 *  `onVibraHeard` would. */
function heardCore(still = false): { core: Core; hear: (e: VibraHeard | null) => void } {
  const base = createMockCore({ tickMs: 20, still });
  let listener: ((e: VibraHeard | null) => void) | null = null;
  const core: Core = {
    ...base,
    onVibraHeard: (f) => {
      listener = f;
      return () => {
        listener = null;
      };
    },
  };
  return { core, hear: (e) => listener?.(e) };
}

describe("what the person feels of the phone", () => {
  it("offers each choice on, but the vibra's look where the device vibrates; keeps them per browser", () => {
    const android = createAppStore(createMockCore(), fakeDeps({ feel: ANDROID })).getState();
    expect([android.haptics, android.vibraVibrate, android.vibraLook, android.vibraBuzz]).toEqual([
      true,
      true,
      false,
      true,
    ]);
    const desktop = createAppStore(createMockCore(), fakeDeps({ feel: NO_FEEL })).getState();
    expect([desktop.vibraLook, desktop.vibraBuzz]).toEqual([true, true]);
    // kept: what was chosen, whatever the default (a browser that kept nothing else)
    const deps = fakeDeps({ feel: ANDROID, fresh: true });
    const s = createAppStore(createMockCore(), deps);
    s.getState().setVibraLook(true);
    s.getState().setVibraBuzz(false);
    s.getState().setVibraVibrate(false);
    s.getState().setHaptics(false);
    expect([...deps.stored.entries()].sort()).toEqual(
      [
        [BUZZ_KEY, "off"],
        [HAPTICS_KEY, "off"],
        [VIBRA_LOOK_KEY, "on"],
        [VIBRATE_KEY, "off"],
      ].sort(),
    );
    const again = createAppStore(createMockCore(), { ...fakeDeps({ feel: ANDROID }), prefs: deps.prefs }).getState();
    expect([again.haptics, again.vibraVibrate, again.vibraLook, again.vibraBuzz]).toEqual([false, false, true, false]);
  });

  it("offers the buzz at −10 dB; keeps a level chosen and reads it back, anything else its fallback", () => {
    expect(LEVEL.fallback).toBe(-10);
    expect(createAppStore(createMockCore(), fakeDeps()).getState().vibraBuzzLevel).toBe(-10);
    expect(buzzLevelOf(null)).toBe(-10);
    expect(["-30", "0", "-17"].map(buzzLevelOf)).toEqual([-30, 0, -17]);
    for (const v of ["", " ", "-31", "1", "-10.5", "loud", "NaN", "Infinity"]) expect(buzzLevelOf(v), v).toBe(-10);
    const deps = fakeDeps({ fresh: true });
    const s = createAppStore(createMockCore(), deps);
    s.getState().setVibraBuzzLevel(-24);
    expect([s.getState().vibraBuzzLevel, deps.stored.get(BUZZ_LEVEL_KEY)]).toEqual([-24, "-24"]);
    const again = createAppStore(createMockCore(), { ...fakeDeps(), prefs: deps.prefs }).getState();
    expect(again.vibraBuzzLevel).toBe(-24);
    // a level the slider cannot give: the fallback, kept as such
    s.getState().setVibraBuzzLevel(-40);
    expect([s.getState().vibraBuzzLevel, deps.stored.get(BUZZ_LEVEL_KEY)]).toEqual([-10, "-10"]);
  });

  it("hears a browser that kept only the buzz's on or off at the fallback level, off still off", () => {
    for (const [kept, on] of [
      ["off", false],
      ["on", true],
    ] as const) {
      const deps = fakeDeps();
      deps.stored.set(BUZZ_KEY, kept);
      const s = createAppStore(createMockCore(), deps).getState();
      expect([s.vibraBuzz, s.vibraBuzzLevel], kept).toEqual([on, LEVEL.fallback]);
      // nothing written for it until a level is chosen
      expect(deps.stored.has(BUZZ_LEVEL_KEY)).toBe(false);
    }
  });

  it("gives the buzz its level from the start and as it changes; a level previewed is heard, not kept", () => {
    const deps = fakeDeps();
    deps.stored.set(BUZZ_LEVEL_KEY, "-20");
    const s = createAppStore(createMockCore(), deps);
    expect(deps.haptics.levels).toEqual([-20]);
    // the slider moving: heard at once, the kept level as it was
    s.getState().previewBuzzLevel(-3);
    expect(deps.haptics.levels).toEqual([-20, -3]);
    expect([s.getState().vibraBuzzLevel, deps.stored.get(BUZZ_LEVEL_KEY)]).toEqual([-20, "-20"]);
    // settled there: kept, and given as the kept level
    s.getState().setVibraBuzzLevel(-3);
    expect(deps.haptics.levels).toEqual([-20, -3, -3]);
    // the buzz turned off and on again: its level as it was, not given again
    s.getState().setVibraBuzz(false);
    s.getState().setVibraBuzz(true);
    expect(deps.haptics.levels).toEqual([-20, -3, -3]);
    // the level apart from the other calls: no vibra, no buzz from it
    expect(deps.haptics.calls).toEqual([]);
  });

  it("ticks a key's press only while wanted", () => {
    const deps = fakeDeps({ feel: ANDROID });
    const s = createAppStore(createMockCore(), deps).getState();
    s.tick();
    s.setHaptics(false);
    s.tick();
    expect(deps.haptics.calls).toEqual(["tick"]);
  });

  it("vibrates and buzzes with an incoming call's vibrating alert, and stops when it is answered", async () => {
    const h = await phone(ANDROID);
    const calls = h.deps.haptics.calls;
    expect(calls).toEqual([]);
    h.store.getState().phoneCommand({ cmd: "call", from: "+15551234" });
    await until(() => calls.includes("vibrate on"));
    expect(calls).toEqual(["vibrate on", "buzz on"]);
    expect(vibraRuns(h.store.getState())).toBe(true);
    // the device vibrates: no look unless asked for
    expect(vibraShows(h.store.getState())).toBe(false);
    // its rhythm: off, then on again
    await until(() => calls.length >= 4);
    expect(calls.slice(2, 4)).toEqual(["vibrate off", "buzz off"]);
    await until(() => calls.length >= 6);
    expect(calls.slice(4, 6)).toEqual(["vibrate on", "buzz on"]);
    // the person turns the device's vibration off while it rings: it stops, the buzz goes on
    h.store.getState().setVibraVibrate(false);
    expect(calls.at(-1)).toBe("vibrate off");
    h.store.getState().setVibraVibrate(true);
    // answered (the send key): all of it stops
    const send = h.store.getState().phone?.face.names.indexOf("send") ?? -1;
    h.store.getState().phoneCommand({ cmd: "hold", key: send, ms: 100 });
    await until(() => !vibraRuns(h.store.getState()));
    expect(h.deps.haptics.facts()).toMatchObject({ vibrating: false, buzz: { on: false } });
    h.store.getState().stop();
  });

  it("follows the motor as the status reports it: a call's alert on and off, still while paused, off at the hang-up", async () => {
    const h = await phone(ANDROID);
    const motor = h.store.getState().vibra;
    const told: boolean[] = [];
    motor.listen((on) => told.push(on));
    expect(motor.on).toBe(false);
    h.store.getState().phoneCommand({ cmd: "call", from: "+15551234" });
    await until(() => told.length >= 3);
    // its rhythm, edge by edge, as the status says it
    expect(told.slice(0, 3)).toEqual([true, false, true]);
    expect(motor.on).toBe(vibraRuns(h.store.getState()));
    h.store.getState().phoneCommand({ cmd: "pause" });
    await until(() => !motor.on);
    h.store.getState().phoneCommand({ cmd: "resume" });
    h.store.getState().phoneCommand({ cmd: "hangup", from: "" });
    await until(() => !vibraRuns(h.store.getState()));
    expect(motor.on).toBe(false);
    h.store.getState().stop();
  });

  it("runs the motor from the start and holds it where the demo is asked to (`?vibra=on`, the still page's shots)", async () => {
    const h = await started({ tickMs: 20, vibra: "on" }, createMockCore({ tickMs: 20, vibra: "on" }), { feel: IPHONE });
    await h.store.getState().powerOn("dies/cd34-0200/r1/final.nor");
    await running(h);
    expect(h.store.getState().vibra.on).toBe(true);
    expect(vibraShows(h.store.getState())).toBe(true);
    // held: still on several ticks later
    await new Promise((ok) => setTimeout(ok, 200));
    expect(h.store.getState().vibra.on).toBe(true);
    h.store.getState().stop();
  });

  it("stops with the machine paused, and buzzes only with the phone's sound", async () => {
    const h = await phone(IPHONE);
    const calls = h.deps.haptics.calls;
    h.store.getState().phoneCommand({ cmd: "call", from: "+15551234" });
    await until(() => calls.includes("buzz on"));
    // an iPhone: never the device's vibration, the look on
    expect(calls).toEqual(["buzz on"]);
    expect(vibraShows(h.store.getState())).toBe(true);
    h.store.getState().phoneCommand({ cmd: "pause" });
    await until(() => calls.at(-1) === "buzz off");
    expect(vibraShows(h.store.getState())).toBe(false);
    h.store.getState().phoneCommand({ cmd: "resume" });
    // the phone's own sound off: no buzz, the look still
    const p = h.store.getState().phone;
    if (!p) throw new Error("no phone");
    h.store.setState({ phone: { ...p, options: { ...p.options, sound: false } } });
    await until(() => vibraShows(h.store.getState()));
    expect(h.deps.haptics.facts().buzz.on).toBe(false);
    h.store.getState().phoneCommand({ cmd: "hangup", from: "" });
    await until(() => !vibraRuns(h.store.getState()));
    expect(vibraShows(h.store.getState())).toBe(false);
    h.store.getState().stop();
  });

  it("follows the motor as the sound is heard where the sound carries it: the vibration from each state's moment", async () => {
    const { core, hear } = heardCore();
    const h = await phone(ANDROID, core);
    const calls = h.deps.haptics.calls;
    calls.length = 0;
    // a start heard 40 ms from now: nothing before its moment, then the device's vibration and the buzz's sink
    const t0 = performance.now();
    hear({ on: true, at: t0 + 40 });
    expect(calls).toEqual([]);
    await until(() => calls.includes("vibrate on"));
    expect(performance.now() - t0).toBeGreaterThanOrEqual(35);
    expect(calls).toEqual(["vibrate on", "buzz heard on"]);
    // a stop already heard: at once
    hear({ on: false, at: performance.now() - 5 });
    await until(() => calls.length >= 4);
    expect(calls.slice(2)).toEqual(["vibrate off", "buzz heard off"]);
    // carried, the machine's vibra alone does not vibrate the device: the buzz's set is woken ahead, silent
    calls.length = 0;
    h.store.getState().phoneCommand({ cmd: "call", from: "+15551234" });
    await until(() => calls.includes("buzz on"));
    expect(calls).toEqual(["buzz on"]);
    hear({ on: true, at: performance.now() });
    await until(() => calls.includes("vibrate on"));
    expect(calls).toEqual(["buzz on", "vibrate on", "buzz heard on"]);
    // no longer carried: the status's from then on
    calls.length = 0;
    hear(null);
    await until(() => calls.includes("buzz heard none"));
    expect(calls).not.toContain("vibrate off");
    h.store.getState().phoneCommand({ cmd: "hangup", from: "" });
    await until(() => !vibraRuns(h.store.getState()));
    expect(h.deps.haptics.facts()).toMatchObject({ vibrating: false });
    h.store.getState().stop();
  });

  it("leaves the buzz's sink unheard where the buzz or the phone's sound is off", async () => {
    // the sound's alone (no call, no rhythm of the machine's): the machine held still
    const { core, hear } = heardCore(true);
    const h = await phone(ANDROID, core);
    const calls = h.deps.haptics.calls;
    h.store.getState().setVibraBuzz(false);
    calls.length = 0;
    hear({ on: true, at: performance.now() });
    await until(() => calls.includes("vibrate on"));
    expect(calls).toEqual(["vibrate on"]);
    h.store.getState().setVibraBuzz(true);
    expect(calls.at(-1)).toBe("buzz heard on");
    const p = h.store.getState().phone;
    if (!p) throw new Error("no phone");
    h.store.setState({ phone: { ...p, options: { ...p.options, sound: false } } });
    expect(calls.at(-1)).toBe("buzz heard none");
    h.store.getState().stop();
  });
});

/** The page's clock and its timers (`performance.now`, `window.setTimeout`: what the followers' moments and the buzz's
 *  rest wait on), run by the test from 0: `to(t)` runs what falls due up to `t`, the earliest first, in order. */
function testClock(): { now: () => number; to: (t: number) => void } {
  let now = 0;
  let last = 0;
  const due = new Map<number, { at: number; f: () => void }>();
  vi.spyOn(performance, "now").mockImplementation(() => now);
  vi.spyOn(window, "setTimeout").mockImplementation(((f: () => void, ms?: number) => {
    due.set(++last, { at: now + Math.max(0, ms ?? 0), f });
    return last;
  }) as unknown as typeof window.setTimeout);
  vi.spyOn(window, "clearTimeout").mockImplementation(((id?: number) => {
    if (id !== undefined) due.delete(id);
  }) as unknown as typeof window.clearTimeout);
  return {
    now: () => now,
    to(t) {
      for (;;) {
        let next: [number, { at: number; f: () => void }] | null = null;
        for (const e of due) if (e[1].at <= t && (next === null || e[1].at < next[1].at)) next = e;
        if (next === null) break;
        due.delete(next[0]);
        now = next[1].at;
        next[1].f();
      }
      now = t;
    },
  };
}

/** A vibra's runs as the page's sound plays them (ms on the context's clock, the page's here), the sound's lead over
 *  the machine's word (the ring's fill when a state is said into it) and the output's latency, ms. */
interface Sounded {
  runs: readonly { on: number; off: number }[];
  lead: number;
  latency: number;
}

/** The 6610i 04.40's start's two runs as the sink took them [C:run: the row's trace, 2026-11-14]: 620 ms on, 705 ms
 *  off, 560 ms on. */
const TUNE = [
  { on: 20000, off: 20620 },
  { on: 21325, off: 21885 },
] as const;

/** Where the buzz's sets ran (ms on the context's clock), the page following the sound `s` with the real follower and
 *  buzz: the machine's word (the status's vibra) `lead` ms ahead of the sound, each on said into the sound then (the
 *  core's `onVibraAhead`: one more); each state heard as its sample plays, `latency` ms before the output plays it
 *  (`onVibraHeard`'s `at`; the on's one fewer with it). The sets are a stand-in's, its wake and rest on the clock. */
function sets(s: Sounded): { from: number; to: number }[] {
  const clock = testClock();
  const ctx = {
    get currentTime() {
      return clock.now() / 1000;
    },
    state: "running" as AudioContextState,
  };
  const ran: { from: number; to: number }[] = [];
  let run: { from: number; to: number } | null = null;
  const param = {
    value: 0,
    cancelScheduledValues: () => undefined,
    setValueAtTime: () => undefined,
    setTargetAtTime: () => undefined,
    linearRampToValueAtTime: () => undefined,
  };
  const graph: BuzzGraph = {
    envelope: param as unknown as AudioParam,
    level: param as unknown as AudioParam,
    wake(when) {
      if (run === null) {
        run = { from: when * 1000, to: Infinity };
        ran.push(run);
      }
      return null;
    },
    speed: () => null,
    controlled: () => run !== null,
    rest(when) {
      if (run === null) return;
      run.to = (when ?? ctx.currentTime) * 1000;
      run = null;
    },
    sources: () => (run === null ? 0 : 4),
    stop() {
      graph.rest();
    },
  };
  const buzz = new Buzz(
    () => ctx as unknown as BaseAudioContext,
    () => graph,
  );
  const haptics: Haptics = {
    feel: NO_FEEL,
    tick: () => undefined,
    takeTap: () => false,
    vibrate: () => undefined,
    buzz: (on) => {
      buzz.set(on);
    },
    buzzHeard: (on) => {
      buzz.heard(on);
    },
    buzzAhead: (on) => {
      buzz.ahead(on);
    },
    buzzLevel: () => undefined,
    sink: () => undefined,
    facts: () => ({ tick: "none", vibra: false, vibrating: false, buzz: buzz.facts() }),
    dispose: () => {
      buzz.dispose();
    },
  };
  const phone = { state: "running", status: { powered: true, paused: false, vibra: false }, options: { sound: true } };
  const store = createStore(() => ({ phone, vibraBuzz: true, vibraVibrate: false, feel: NO_FEEL }));
  const vibra = (on: boolean) => {
    store.setState({ phone: { ...phone, status: { ...phone.status, vibra: on } } });
  };
  let hear: ((e: VibraHeard | null) => void) | null = null;
  let ahead: ((e: VibraAhead | null) => void) | null = null;
  followVibra(
    store as unknown as StoreApi<AppState>,
    haptics,
    (f) => {
      hear = f;
      return () => undefined;
    },
    (f) => {
      ahead = f;
      return () => undefined;
    },
  );
  let ons = 0;
  const events: { t: number; act: () => void }[] = [];
  for (const r of s.runs) {
    events.push({
      t: r.on - s.lead,
      act: () => {
        vibra(true);
        ons++;
        ahead?.({ ons, at: clock.now() });
      },
    });
    events.push({ t: r.off - s.lead, act: () => vibra(false) });
    events.push({
      t: r.on,
      act: () => {
        hear?.({ on: true, at: r.on + s.latency });
        ons--;
        ahead?.({ ons, at: r.on + s.latency });
      },
    });
    events.push({ t: r.off, act: () => hear?.({ on: false, at: r.off + s.latency }) });
  }
  events.sort((a, b) => a.t - b.t);
  for (const e of events) {
    clock.to(e.t);
    e.act();
  }
  clock.to((s.runs.at(-1)?.off ?? 0) + 2000);
  return ran;
}

/** The share of the buzz's level taken as its start heard: its pull goes with the motor's speed squared (./buzz.ts). */
const HEARD_SHARE = 0.1;
/** The sink's motor's spin-up from rest to that share, ms: the start of a buzz whose set runs as its motor starts. */
const SPIN_UP_MS = -BUZZ.tauUp * Math.log(1 - Math.sqrt(HEARD_SHARE)) * 1000;

/** What the sets made of each run of `s`, in words, where it went wrong: no set running at its onset (its motor's start
 *  driving nothing), its first sample heard later than the motor's spin-up (the set running and the sink's motor past
 *  its share: the sink drives it sample by sample from its onset), a moment within the run, its close included, with
 *  no set (a dropout). */
function faults(s: Sounded, ran: { from: number; to: number }[]): string[] {
  const running = (t: number) => ran.some((x) => x.from <= t && t < x.to);
  return s.runs.flatMap((r, k) => {
    const out: string[] = [];
    if (!running(r.on)) out.push(`run ${k + 1}: no set at its onset`);
    let heard: number | null = null;
    for (let t = r.on; t <= r.off && heard === null; t += 0.1) {
      const speed = 1 - Math.exp(-(t - r.on) / (BUZZ.tauUp * 1000));
      if (running(t) && speed * speed >= HEARD_SHARE) heard = t - r.on;
    }
    if (heard === null || heard > SPIN_UP_MS + 0.1) {
      out.push(`run ${k + 1}: first heard ${heard === null ? "never" : `${heard.toFixed(1)} ms`} after its onset`);
    }
    const close = r.off + (BUZZ.hold + BUZZ.fadeOut) * 1000;
    for (let t = r.on; t <= close; t += 0.5) {
      if (!running(t)) {
        out.push(`run ${k + 1}: no set ${(t - r.on).toFixed(1)} ms into it`);
        break;
      }
    }
    return out;
  });
}

describe("the buzz's set at the sound's onsets, however late its output plays them", () => {
  /** The output's latency, ms: a wireless headset's, far past this host's 42-53 ms [C:run]. */
  const LATENCY = 200;

  it("runs a set at each onset with the sound's queue full: the machine's second start spent before the first is heard", () => {
    const s: Sounded = { runs: TUNE, lead: 1500, latency: LATENCY };
    expect(faults(s, sets(s))).toEqual([]);
  });

  it("runs a set through each run with the queue drained: the machine's first run over before its sound plays", () => {
    const s: Sounded = { runs: TUNE, lead: 790, latency: LATENCY };
    expect(faults(s, sets(s))).toEqual([]);
  });

  it("runs a set at each onset with the queue off: the sound 60 ms behind the machine's word", () => {
    const s: Sounded = { runs: TUNE, lead: 60, latency: LATENCY };
    expect(faults(s, sets(s))).toEqual([]);
  });
});
