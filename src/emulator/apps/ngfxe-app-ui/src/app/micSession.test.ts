// SPDX-License-Identifier: MPL-2.0
// The browser's audio session round the page's microphone (`./micSession.ts`), over a stand-in for
// `navigator.audioSession`: what the page says to it and to its AudioContext, in order, while a phone listens and after;
// and nothing at all from a page that opens no microphone.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createMockCore } from "../core/mock";
import { RELEASE_MS } from "../store/live";
import { createAppStore, type AppStore } from "../store/store";
import { fakeDeps, running } from "../test/harness";
import { pageDeps } from "./page";

const KEY = "dies/ab12-0100/r3/final.nor";
/** Longer than a watch of the context's clock and a rest's wait for a quiet moment together. */
const LONG_MS = 10_000;

/** What the page did, in order. */
let log: string[] = [];
/** The browser refuses the microphone; its audio session takes no word. */
let refuses = false;
let mute = false;

class Context extends EventTarget {
  state = "suspended";
  readonly destination = {};
  private played = 0;
  private since = Date.now();
  get currentTime() {
    return (this.played + (this.state === "running" ? Date.now() - this.since : 0)) / 1000;
  }
  private become(s: string) {
    this.played = this.currentTime * 1000;
    this.since = Date.now();
    this.state = s;
    this.dispatchEvent(new Event("statechange"));
  }
  resume() {
    if (this.state !== "running") log.push("resume");
    return Promise.resolve().then(() => {
      if (this.state !== "running") this.become("running");
    });
  }
  suspend() {
    log.push("suspend");
    return Promise.resolve().then(() => {
      this.become("suspended");
    });
  }
  close() {
    return Promise.resolve();
  }
  createGain() {
    return { gain: { value: 1 }, connect: () => undefined, disconnect: () => undefined };
  }
  createAnalyser() {
    return { fftSize: 0, getFloatTimeDomainData: (d: Float32Array) => d.fill(0) };
  }
}

/** A stream whose tracks live until they are stopped. */
function stream(kind: "mic" | "camera") {
  const track = {
    label: `Fake ${kind}`,
    readyState: "live",
    stop: () => {
      track.readyState = "ended";
      log.push(`${kind} stopped`);
    },
    getSettings: () => ({}),
  };
  const of = (k: string) => (k === kind ? [track] : []);
  return { getTracks: () => [track], getVideoTracks: () => of("camera"), getAudioTracks: () => of("mic") };
}

/** A phone running in the page's own deps, its sound playing; the log begins after. */
async function phone() {
  // the page's own time goes on meanwhile, so that the phone starts
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const core = createMockCore({ tickMs: 20 });
  const own = pageDeps(() => store);
  const deps = fakeDeps();
  if (own.media) deps.media = own.media;
  deps.audio = () => own.audio();
  deps.onAudio = (f) => own.onAudio?.(f);
  const store: AppStore = createAppStore(core, deps);
  await store.getState().start();
  await store.getState().powerOn(KEY);
  await running({ core, store, deps });
  // from here on only the test's own steps are time, however slowly the machine takes them
  vi.setTimerTickMode("manual");
  await vi.advanceTimersByTimeAsync(LONG_MS);
  log = [];
  const uses = async (kind: "mic" | "camera", on: boolean, ms: number) => {
    core.useMedia(kind, on);
    await vi.advanceTimersByTimeAsync(ms);
  };
  return { store, own, uses };
}

beforeEach(() => {
  refuses = false;
  mute = false;
  vi.stubGlobal("AudioContext", Context);
  const session = {
    set type(t: string) {
      if (mute) throw new DOMException("no", "NotSupportedError");
      log.push(t);
    },
  };
  Object.defineProperty(navigator, "audioSession", { value: session, configurable: true });
  const mediaDevices = {
    getUserMedia: (c: MediaStreamConstraints) => {
      const kind = c.audio ? "mic" : "camera";
      log.push(`${kind} asked for`);
      return refuses ? Promise.reject(new DOMException("no", "NotAllowedError")) : Promise.resolve(stream(kind));
    },
    enumerateDevices: () => Promise.resolve([{ kind: "audioinput", deviceId: "m", label: "Fake mic" }]),
  };
  Object.defineProperty(navigator, "mediaDevices", { value: mediaDevices, configurable: true });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  Reflect.deleteProperty(navigator, "audioSession");
  Reflect.deleteProperty(navigator, "mediaDevices");
});

/** The way back: the context suspended, the microphone's way left, the browser's own choice, the sound on. */
const BACK = ["suspend", "playback", "auto", "resume"];

describe("the browser's audio session round the page's microphone", () => {
  it("is told of it before it is asked for, and led back once its last track is stopped", async () => {
    const { store, uses } = await phone();
    await uses("mic", true, 1000);
    expect(store.getState().asks.mic.state).toBe("live");
    expect(log).toEqual(["play-and-record", "mic asked for"]);
    await uses("mic", false, RELEASE_MS - 100);
    expect(log).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(LONG_MS);
    expect(log).toEqual(["play-and-record", "mic asked for", "mic stopped", ...BACK]);
  });

  it("is told nothing by a page that opens no microphone, nor is its sound ever suspended", async () => {
    const { store, uses } = await phone();
    await uses("camera", true, 1000);
    expect(store.getState().asks.camera.state).toBe("live");
    await uses("camera", false, LONG_MS);
    expect(log).toEqual(["camera asked for", "camera stopped"]);
  });

  it("a recording begun before the way back calls it off: one way back, after the last", async () => {
    const { uses } = await phone();
    await uses("mic", true, 1000);
    await uses("mic", false, RELEASE_MS + 100);
    expect(log.at(-1)).toBe("mic stopped");
    await uses("mic", true, LONG_MS);
    const twice = ["play-and-record", "mic asked for", "mic stopped", "play-and-record", "mic asked for"];
    expect(log).toEqual(twice);
    await uses("mic", false, LONG_MS);
    expect(log).toEqual([...twice, "mic stopped", ...BACK]);
  });

  it("with the camera open beside it: both let go, one way back once the microphone is", async () => {
    const { uses } = await phone();
    await uses("mic", true, 100);
    await uses("camera", true, 1000);
    await uses("mic", false, 100);
    await uses("camera", false, LONG_MS);
    const asked = ["play-and-record", "mic asked for", "camera asked for"];
    expect(log).toEqual([...asked, "mic stopped", "camera stopped", ...BACK]);
  });

  it("is led back after a refusal, and after the microphones were only listed", async () => {
    refuses = true;
    const { store, own, uses } = await phone();
    await uses("mic", true, LONG_MS);
    expect(store.getState().asks.mic.state).toBe("denied");
    expect(log).toEqual(["play-and-record", "mic asked for", ...BACK]);
    refuses = false;
    log = [];
    await own.media?.devices("mic");
    await vi.advanceTimersByTimeAsync(LONG_MS);
    expect(log).toEqual(["play-and-record", "mic asked for", "mic stopped", ...BACK]);
  });

  it("takes no word: the microphone opens all the same, and the sound goes on after it", async () => {
    mute = true;
    const { store, uses } = await phone();
    await uses("mic", true, 1000);
    expect(store.getState().asks.mic.state).toBe("live");
    await uses("mic", false, LONG_MS);
    expect(log).toEqual(["mic asked for", "mic stopped", "suspend", "resume"]);
  });

  it("where the browser has none, the microphone goes as it came and the sound is never suspended", async () => {
    Reflect.deleteProperty(navigator, "audioSession");
    const { uses } = await phone();
    await uses("mic", true, 1000);
    await uses("mic", false, LONG_MS);
    expect(log).toEqual(["mic asked for", "mic stopped"]);
  });
});
