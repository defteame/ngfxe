// SPDX-License-Identifier: MPL-2.0
// The page's sound in the store (`Deps.onAudio`, `../app/audio.ts`), sounds kept whole played in the page, and how many
// a phone keeps (*Captured sounds kept*).

import { describe, expect, it, vi } from "vitest";

import { createMockCore } from "../core/mock";
import { fakeDeps, running, type FakeDeps } from "../test/harness";
import type { MediaDeps } from "./state";
import { soundsKeptOf } from "../model/options/soundsKept";
import { createAppStore } from "./store";

/** An image whose machine stops on purpose. */
const CRASH = "images/crash.nor";
const KEY = "dies/ab12-0100/r3/final.nor";

/** A context as the store sees it: only compared, and its state read where the page has said nothing of it. */
function context(state = "running"): AudioContext {
  return { state } as unknown as AudioContext;
}

/** A browser with one microphone that allows it. */
function media(): MediaDeps & { streams: MediaStream[] } {
  const streams: MediaStream[] = [];
  return {
    streams,
    devices: () => Promise.resolve([{ id: "m1", label: "Mic One" }]),
    open: () => {
      const s = { getTracks: () => [{ stop: () => undefined }] } as unknown as MediaStream;
      streams.push(s);
      return Promise.resolve(s);
    },
  };
}

/** The store over the demo core and a page whose sound is `first` until the test tells another. */
async function store(first: AudioContext) {
  const core = createMockCore({ tickMs: 20 });
  let tell: (c: AudioContext, held: boolean) => void = () => undefined;
  let now = first;
  const m = media();
  const deps: FakeDeps = {
    ...fakeDeps(),
    media: m,
    audio: () => now,
    // the phone's output on each context: a node of its own, named for the context
    audioOutput: (c) => ({ outputOf: c }) as unknown as AudioNode,
    onAudio(f) {
      tell = f;
    },
  };
  const st = createAppStore(core, deps);
  await st.getState().start();
  const attach = vi.spyOn(core, "attachAudio");
  const mic = vi.spyOn(core, "attachMic");
  return {
    core,
    st,
    h: { core, store: st, deps },
    attach,
    mic,
    streams: m.streams,
    /** The page says its sound changed: `c` (a new context made current) and held or not. */
    say(c: AudioContext, held: boolean) {
      now = c;
      tell(c, held);
    },
  };
}

describe("the page's sound in the store", () => {
  it("holds the sign as the page says, for the context the core plays to", async () => {
    const one = context("suspended");
    const t = await store(one);
    // said before a phone had the sound: kept, and taken at Power on
    t.say(one, true);
    expect(t.st.getState().soundHeld).toBe(false);
    await t.st.getState().powerOn(KEY);
    await running(t.h);
    expect(t.attach).toHaveBeenCalledWith(one, t.st.getState().audioQueue, { outputOf: one });
    expect(t.st.getState().soundHeld).toBe(true);
    t.say(one, false);
    expect(t.st.getState().soundHeld).toBe(false);
    // running silent (its clock stopped): held
    t.say(one, true);
    expect(t.st.getState().soundHeld).toBe(true);
    expect(t.attach).toHaveBeenCalledTimes(1);
  });

  it("gives a context that replaced the page's to the core, with the queue chosen, and lets the sign go", async () => {
    const one = context();
    const t = await store(one);
    await t.st.getState().powerOn(KEY);
    await running(t.h);
    t.st.getState().setAudioQueue(800);
    t.say(one, true);
    expect(t.st.getState().soundHeld).toBe(true);
    const two = context();
    t.say(two, false);
    // through the phone's output on the new context
    expect(t.attach).toHaveBeenLastCalledWith(two, 800, { outputOf: two });
    expect(t.attach).toHaveBeenCalledTimes(2);
    expect(t.st.getState().soundHeld).toBe(false);
    // told again of the same: not given twice
    t.say(two, false);
    expect(t.attach).toHaveBeenCalledTimes(2);
  });

  it("gives the sound and the live microphone to the core in the place of one that was gone", async () => {
    const one = context();
    const t = await store(one);
    await t.st.getState().askLive("mic");
    t.st.getState().select(CRASH);
    t.st.getState().setDraft({ mic_file: "live" });
    await t.st.getState().powerOn(CRASH);
    const failed = () =>
      vi.waitFor(
        () => {
          expect(t.st.getState().phone?.state).toMatchObject({ panicked: expect.any(String) as string });
        },
        { timeout: 10_000 },
      );
    await failed();
    expect(t.attach).toHaveBeenCalledTimes(1);
    expect(t.mic).toHaveBeenCalledTimes(1);
    await t.st.getState().restart("kept");
    expect(t.attach).toHaveBeenCalledTimes(2);
    expect(t.attach).toHaveBeenLastCalledWith(one, t.st.getState().audioQueue, { outputOf: one });
    expect(t.mic).toHaveBeenCalledTimes(2);
    await failed();
  });

  it("gives neither again at a restart in the same core", async () => {
    const t = await store(context());
    await t.st.getState().powerOn(KEY);
    await running(t.h);
    await t.st.getState().restart("kept");
    await running(t.h);
    expect(t.attach).toHaveBeenCalledTimes(1);
  });

  it("gives the new context to the live microphone too, its stream as it was", async () => {
    const one = context();
    const t = await store(one);
    await t.st.getState().askLive("mic");
    await t.st.getState().powerOn(KEY);
    await running(t.h);
    expect(t.mic).toHaveBeenCalledTimes(1);
    expect(t.mic.mock.calls[0]?.[2]).toBe(one);
    const two = context();
    t.say(two, false);
    await vi.waitFor(() => {
      expect(t.mic).toHaveBeenCalledTimes(2);
    });
    expect(t.mic.mock.calls[1]?.[0]).toBe(t.streams[0]);
    expect(t.mic.mock.calls[1]?.[1]).toBe("Mic One");
    expect(t.mic.mock.calls[1]?.[2]).toBe(two);
    await vi.waitFor(() => {
      expect(t.st.getState().live.mic.attached?.name).toBe("Mic One");
    });
    expect(t.streams).toHaveLength(1);
  });

  it("gives nothing before a phone had the page's sound", async () => {
    const one = context();
    const t = await store(one);
    t.say(context(), false);
    expect(t.attach).not.toHaveBeenCalled();
  });

  it("gives nothing where the host plays the sound itself (the desktop's), and holds no sign", async () => {
    const one = context("suspended");
    const t = await store(one);
    const info = t.st.getState().info;
    if (!info) throw new Error("no core info");
    t.st.setState({ info: { ...info, capabilities: info.capabilities.filter((c) => c !== "page_audio") } });
    await t.st.getState().powerOn(KEY);
    await running(t.h);
    t.say(one, true);
    t.say(context(), true);
    expect(t.attach).toHaveBeenCalledTimes(1);
    // no output of the page's: the host plays the phone's sound
    expect(t.attach).toHaveBeenCalledWith(one, t.st.getState().audioQueue, undefined);
    expect(t.st.getState().soundHeld).toBe(false);
  });
});

/** A page that plays sounds kept whole: each play's sound, its stop, and its end as the test says it. */
function player(refuse = false) {
  const plays: { blob: Blob; stop: ReturnType<typeof vi.fn>; end: () => void }[] = [];
  const playSound = (blob: Blob) => {
    if (refuse) return Promise.reject(new Error("the sound could not be read"));
    let end: () => void = () => undefined;
    const ended = new Promise<void>((ok) => {
      end = ok;
    });
    const stop = vi.fn(() => {
      end();
    });
    plays.push({ blob, stop, end });
    return Promise.resolve({ seconds: 2, ended, stop });
  };
  return { plays, playSound };
}

/** The store over the demo core, a page playing as `player` does, and sounds kept whole named `names`. */
async function takes(names: string[], refuse = false) {
  const core = createMockCore({ tickMs: 20 });
  const pl = player(refuse);
  const deps: FakeDeps = { ...fakeDeps(), playSound: pl.playSound };
  const st = createAppStore(core, deps);
  await st.getState().start();
  for (const name of names) core.emitDownload({ name, blob: new Blob([new Uint8Array(44 + 64_000)]) });
  return { core, st, ...pl };
}

const take = (i: number) => `sound-lle-20261103-1500${String(i).padStart(2, "0")}.wav`;

describe("a sound kept whole played in the page", () => {
  it("plays: its line says so at once, and is let go once it ends", async () => {
    const t = await takes([take(1), take(2)]);
    t.st.getState().playSound(take(1));
    expect(t.st.getState().playing).toMatchObject({ name: take(1), seconds: 2 });
    await vi.waitFor(() => {
      expect(t.plays).toHaveLength(1);
    });
    expect(t.plays[0]?.blob).toBe(t.st.getState().sounds[0]?.blob);
    t.plays[0]?.end();
    await vi.waitFor(() => {
      expect(t.st.getState().playing).toBeNull();
    });
  });

  it("plays one at a time: another stops the one playing", async () => {
    const t = await takes([take(1), take(2)]);
    t.st.getState().playSound(take(1));
    await vi.waitFor(() => {
      expect(t.plays).toHaveLength(1);
    });
    t.st.getState().playSound(take(2));
    expect(t.plays[0]?.stop).toHaveBeenCalled();
    await vi.waitFor(() => {
      expect(t.plays).toHaveLength(2);
    });
    // the first's end is no news: the second plays on
    await Promise.resolve();
    expect(t.st.getState().playing?.name).toBe(take(2));
  });

  it("stops at Stop, and when its line goes (the oldest let go)", async () => {
    const t = await takes([take(1)]);
    t.st.getState().playSound(take(1));
    await vi.waitFor(() => {
      expect(t.plays).toHaveLength(1);
    });
    t.st.getState().stopSound();
    expect(t.plays[0]?.stop).toHaveBeenCalledTimes(1);
    expect(t.st.getState().playing).toBeNull();
    t.st.getState().playSound(take(1));
    await vi.waitFor(() => {
      expect(t.plays).toHaveLength(2);
    });
    for (let i = 2; i < 2 + soundsKeptOf(null); i++) {
      t.core.emitDownload({ name: take(i), blob: new Blob([new Uint8Array(44 + 32_000)]) });
    }
    expect(t.st.getState().sounds.some((x) => x.name === take(1))).toBe(false);
    expect(t.plays[1]?.stop).toHaveBeenCalled();
    expect(t.st.getState().playing).toBeNull();
  });

  it("says a sound the page could not play, in words", async () => {
    const t = await takes([take(1)], true);
    t.st.getState().playSound(take(1));
    await vi.waitFor(() => {
      expect(t.st.getState().playing).toBeNull();
    });
    expect(t.st.getState().message).toEqual({
      text: `${take(1)} did not play: the sound could not be read`,
      error: true,
    });
  });
});

describe("a sound kept whole on the running phone", () => {
  it("is listed to play and save, never said on the bar nor as a toast; nor saved at once", async () => {
    const core = createMockCore({ tickMs: 20 });
    const deps = fakeDeps();
    const st = createAppStore(core, deps);
    await st.getState().start();
    await st.getState().powerOn("phone:everyday");
    await running({ core, store: st, deps });
    const notices: string[] = [];
    const off = st.subscribe((s, before) => {
      if (s.notice !== null && s.notice !== before.notice) notices.push(s.notice.text);
    });
    core.emitDownload({ name: take(7), blob: new Blob([new Uint8Array(44 + 32_000)]) });
    off();
    expect(st.getState().sounds.map((x) => x.name)).toEqual([take(7)]);
    expect(notices).toEqual([]);
    expect(deps.saved).toEqual([]);
    st.getState().stop(true);
  });
});

describe("the sounds a phone keeps", () => {
  /** A running phone that keeps `kept` sounds, its commands and its kept options caught. */
  async function keeping(kept: number) {
    const core = createMockCore({ tickMs: 20 });
    const deps = fakeDeps();
    const st = createAppStore(core, deps);
    await st.getState().start();
    await st.getState().powerOn("phone:everyday");
    await running({ core, store: st, deps });
    const p = st.getState().phone;
    if (p) st.setState({ phone: { ...p, options: { ...p.options, sounds_kept: kept } } });
    const sent = vi.spyOn(core, "command");
    const remembered = vi.spyOn(core, "remember");
    const add = (from: number, to: number) => {
      for (let i = from; i < to; i++)
        core.emitDownload({ name: take(i), blob: new Blob([new Uint8Array(44 + 32_000)]) });
    };
    return { core, st, sent, remembered, add };
  }

  it("keeps as many as the running phone keeps, the oldest let go first and counted", async () => {
    const t = await keeping(5);
    t.add(1, 9);
    expect(t.st.getState().sounds.map((x) => x.name)).toEqual([4, 5, 6, 7, 8].map(take));
    expect(t.st.getState().soundsLetGo).toBe(3);
    // when each was captured: its name's stamp (UTC)
    expect(t.st.getState().sounds[0]?.at).toBe(Date.UTC(2026, 10, 3, 15, 0, 4));
    t.st.getState().stop(true);
  });

  it("lets the oldest go at once when it keeps fewer, tells the phone's folder, and keeps the count with the phone", async () => {
    const t = await keeping(10);
    t.add(1, 9);
    expect(t.st.getState().sounds).toHaveLength(8);
    t.st.getState().changeRunning({ sounds_kept: 5 });
    expect(t.st.getState().sounds.map((x) => x.name)).toEqual([4, 5, 6, 7, 8].map(take));
    expect(t.st.getState().soundsLetGo).toBe(3);
    expect(t.sent.mock.calls.map((c) => c[0])).toContainEqual({ cmd: "keep_sounds", count: 5 });
    expect(t.remembered.mock.calls.at(-1)?.[1].sounds_kept).toBe(5);
    expect(t.st.getState().phone?.options.sounds_kept).toBe(5);
    // more kept: nothing comes back, nothing more let go
    t.st.getState().changeRunning({ sounds_kept: 20 });
    expect(t.st.getState().sounds).toHaveLength(5);
    expect(t.st.getState().soundsLetGo).toBe(3);
    t.st.getState().stop(true);
  });

  it("keeps none once Keep captured sounds is off: every one deleted, the folder told, none taken after", async () => {
    const t = await keeping(10);
    // a phone that does not say keeps them, as a browser does
    expect(t.st.getState().phone?.options.keep_sounds).toBeUndefined();
    t.add(1, 4);
    expect(t.st.getState().sounds).toHaveLength(3);
    t.st.getState().changeRunning({ keep_sounds: false });
    expect(t.st.getState().sounds).toEqual([]);
    expect(t.st.getState().soundsLetGo).toBe(0);
    expect(t.sent.mock.calls.map((c) => c[0])).toContainEqual({ cmd: "keep_sounds", count: 0 });
    expect(t.remembered.mock.calls.at(-1)?.[1].keep_sounds).toBe(false);
    // one closed as it was turned off: not offered
    t.add(4, 6);
    expect(t.st.getState().sounds).toEqual([]);
    // on again: its count again, and kept from then on
    t.st.getState().changeRunning({ keep_sounds: true });
    expect(t.sent.mock.calls.at(-1)?.[0]).toEqual({ cmd: "keep_sounds", count: 10 });
    t.add(6, 8);
    expect(t.st.getState().sounds.map((x) => x.name)).toEqual([6, 7].map(take));
    t.st.getState().stop(true);
  });
});
