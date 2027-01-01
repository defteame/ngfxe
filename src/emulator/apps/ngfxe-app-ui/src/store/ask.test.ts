// SPDX-License-Identifier: MPL-2.0
// This device's camera and microphone asked for when the phone uses them (a new phone's `ask`, `./live.ts`), and the
// desktop's own question (`host_capture`): its answer kept with the phone, Allow naming the host's device, Don't allow
// keeping the phone's own; and a system that asks itself (`host_asks`, Android), which the page leaves the question to.

import { afterEach, describe, expect, it, vi } from "vitest";

import type { LiveKind, MediaDeps } from "./state";
import { createMockCore, type DemoCore } from "../core/mock";
import type { Core, CoreInfo } from "../core/types";
import { fakeDeps, running } from "../test/harness";
import { CARDS, HOST_LOOK_MS, HOST_START_MS, RELEASE_MS } from "./live";
import { markUnasked } from "../model/options/mediaWhere";
import { createAppStore } from "./store";

const KEY = "dies/ab12-0100/r3/final.nor";

type FakeStream = MediaStream & { stopped: () => boolean };

/** A stream whose tracks have a label and can be stopped. */
function stream(label: string): FakeStream {
  const stop = vi.fn();
  const track = { label, stop };
  return {
    getTracks: () => [track],
    getVideoTracks: () => [track],
    getAudioTracks: () => [track],
    stopped: () => stop.mock.calls.length > 0,
  } as unknown as FakeStream;
}

/** A browser: each open answered as `answer` says — `grant`, refused with an error's name (`unasked:` before it: at
 *  once, with no prompt — the page's `markUnasked`), or `never` (its prompt left open); its kept permission as `kept`. */
function browser(answer: Partial<Record<LiveKind, string>> = {}, kept = "prompt") {
  const opened: { kind: LiveKind; s: FakeStream }[] = [];
  const asked: LiveKind[] = [];
  const pending: { kind: LiveKind; ok: (s: MediaStream) => void }[] = [];
  const media: MediaDeps = {
    devices: () => Promise.resolve([]),
    open: (kind) => {
      asked.push(kind);
      const a = answer[kind] ?? "grant";
      if (a === "never") return new Promise((ok) => pending.push({ kind, ok }));
      if (a.startsWith("unasked:")) {
        const e = new DOMException("refused", a.slice("unasked:".length));
        markUnasked(e, 3, false);
        return Promise.reject(e);
      }
      if (a !== "grant") return Promise.reject(new DOMException("refused", a));
      const s = stream(kind === "camera" ? "Fake Cam" : "Fake Mic");
      opened.push({ kind, s });
      return Promise.resolve(s);
    },
    permission: () => Promise.resolve(kept as PermissionState),
  };
  return { media, opened, asked, pending };
}

async function phone(b: ReturnType<typeof browser>, core: DemoCore = createMockCore({ tickMs: 20 }), wrap?: Core) {
  const deps = { ...fakeDeps(), media: b.media };
  const st = createAppStore(wrap ?? core, deps);
  await st.getState().start();
  // a new phone's options: asked for on demand
  expect(st.getState().draft).toMatchObject({ camera: "ask", mic_file: "ask" });
  await st.getState().powerOn(KEY);
  await running({ core: wrap ?? core, store: st, deps });
  const cards = vi.spyOn(wrap ?? core, "cameraCard");
  return { st, core, cards };
}

afterEach(() => {
  vi.useRealTimers();
});

describe("this computer's camera and microphone asked for when the phone uses them", () => {
  it("are not asked for at Power on; the camera is, the moment the phone uses it, and let go after it", async () => {
    const b = browser();
    const { st, core, cards } = await phone(b);
    expect(b.asked).toEqual([]);
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(st.getState().asks.camera.state).toBe("live");
    });
    expect(b.asked).toEqual(["camera"]);
    expect(cards.mock.calls.map((c) => c[0])).toEqual([CARDS.asking, []]);
    expect(st.getState().live.camera.attached?.name).toBe("Fake Cam");
    await vi.waitFor(() => {
      expect(st.getState().phone?.status.live_camera).toBe("Fake Cam");
    });
    // the phone done with it: held a while (a photo shown, the viewfinder back), then let go
    vi.useFakeTimers();
    core.useMedia("camera", false);
    vi.advanceTimersByTime(RELEASE_MS - 100);
    expect(b.opened[0]?.s.stopped()).toBe(false);
    core.useMedia("camera", true);
    core.useMedia("camera", false);
    vi.advanceTimersByTime(RELEASE_MS - 100);
    expect(b.opened[0]?.s.stopped()).toBe(false);
    vi.advanceTimersByTime(200);
    expect(b.opened[0]?.s.stopped()).toBe(true);
    expect(st.getState().asks.camera.state).toBe("idle");
    expect(st.getState().live.camera.attached).toBeNull();
    vi.useRealTimers();
    // used again: opened again, once, the microphone never asked
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(st.getState().asks.camera.state).toBe("live");
    });
    expect(b.asked).toEqual(["camera", "camera"]);
  });

  it("a grant the browser kept opens with no prompt and no bar; the card says the camera starts", async () => {
    const b = browser({}, "granted");
    const { st, core, cards } = await phone(b);
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(st.getState().asks.camera.state).toBe("live");
    });
    expect(cards.mock.calls[0]?.[0]).toEqual(CARDS.opening);
  });

  it("refused: said, the card saying so, never asked again by itself; Ask again asks", async () => {
    const b = browser({ camera: "NotAllowedError" });
    const { st, core, cards } = await phone(b);
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(st.getState().asks.camera.state).toBe("denied");
    });
    expect(st.getState().asks.camera.reason).toBe("blocked");
    expect(cards.mock.calls.at(-1)?.[0]).toEqual(CARDS.blocked);
    // the phone stops and starts using it: no prompt again
    core.useMedia("camera", false);
    core.useMedia("camera", true);
    await new Promise((ok) => setTimeout(ok, 50));
    expect(b.asked).toEqual(["camera"]);
    expect(st.getState().asks.camera.state).toBe("denied");
    // the person's Ask again
    st.getState().allowAsked("camera");
    await vi.waitFor(() => {
      expect(b.asked).toEqual(["camera", "camera"]);
    });
    // a camera missing and a camera busy have their own words
    const missing = browser({ camera: "NotFoundError" });
    const m = await phone(missing);
    m.core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(m.cards.mock.calls.at(-1)?.[0]).toEqual(CARDS.missing);
    });
  });

  it("refused without asking: counted at each refusal so, Ask again included; a refusal after a prompt, or a grant, starts it over", async () => {
    const answer: Partial<Record<LiveKind, string>> = { camera: "unasked:NotAllowedError" };
    const b = browser(answer);
    const { st, core } = await phone(b);
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(st.getState().asks.camera).toMatchObject({ state: "denied", reason: "blocked", unasked: 1 });
    });
    st.getState().allowAsked("camera");
    await vi.waitFor(() => {
      expect(st.getState().asks.camera).toMatchObject({ state: "denied", unasked: 2 });
    });
    // a person's no to a prompt: refused, not without asking
    answer.camera = "NotAllowedError";
    st.getState().allowAsked("camera");
    await vi.waitFor(() => {
      expect(b.asked.filter((k) => k === "camera")).toHaveLength(3);
      expect(st.getState().asks.camera).toMatchObject({ state: "denied", unasked: 0 });
    });
    answer.camera = "unasked:NotAllowedError";
    st.getState().allowAsked("camera");
    await vi.waitFor(() => {
      expect(st.getState().asks.camera.unasked).toBe(1);
    });
    // allowed at last: open, the count gone
    answer.camera = "grant";
    st.getState().allowAsked("camera");
    await vi.waitFor(() => {
      expect(st.getState().asks.camera).toMatchObject({ state: "live", unasked: 0 });
    });
  });

  it("folded into its sign: until the answer is another, however often the phone uses it", async () => {
    const answer: Partial<Record<LiveKind, string>> = { camera: "NotFoundError" };
    const { st, core } = await phone(browser(answer));
    const ask = () => st.getState().asks.camera;
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(ask()).toMatchObject({ state: "denied", reason: "missing", folded: false });
    });
    st.getState().foldAsk("camera", true);
    expect(ask()).toMatchObject({ state: "denied", reason: "missing", folded: true });
    st.getState().allowAsked("camera");
    await vi.waitFor(() => {
      expect(ask()).toMatchObject({ state: "denied", folded: false });
    });
    st.getState().foldAsk("camera", true);
    core.useMedia("camera", false);
    await vi.waitFor(() => {
      expect(ask().inUse).toBe(false);
    });
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(ask()).toMatchObject({ inUse: true, folded: true });
    });
  });

  it("blocked, and allowed in the browser's settings since: opened at the phone's next use, with no question", async () => {
    const answer: Partial<Record<LiveKind, string>> = { mic: "NotAllowedError" };
    const b = browser(answer);
    const { st, core } = await phone(b);
    const ask = () => st.getState().asks.mic;
    core.useMedia("mic", true);
    await vi.waitFor(() => {
      expect(ask()).toMatchObject({ state: "denied", reason: "blocked" });
    });
    st.getState().foldAsk("mic", true);
    core.useMedia("mic", false);
    await vi.waitFor(() => {
      expect(ask()).toMatchObject({ inUse: false, folded: true });
    });
    b.media.permission = () => Promise.resolve("granted");
    delete answer.mic;
    core.useMedia("mic", true);
    await vi.waitFor(() => {
      expect(ask().state).toBe("live");
    });
  });

  it("pending: the card waits; kept to the test card by the person, an answer at last is let go", async () => {
    const b = browser({ camera: "never" });
    const { st, core, cards } = await phone(b);
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(b.asked).toEqual(["camera"]);
    });
    expect(st.getState().asks.camera).toMatchObject({ state: "asking", prompt: true });
    expect(cards.mock.calls.at(-1)?.[0]).toEqual(CARDS.asking);
    st.getState().declineAsked("camera");
    expect(st.getState().asks.camera.state).toBe("declined");
    expect(cards.mock.calls.at(-1)?.[0]).toEqual([]);
    const late = stream("Fake Cam");
    b.pending[0]?.ok(late);
    await vi.waitFor(() => {
      expect(late.stopped()).toBe(true);
    });
    expect(st.getState().live.camera.attached).toBeNull();
    // declined: not asked again this run
    core.useMedia("camera", false);
    core.useMedia("camera", true);
    await new Promise((ok) => setTimeout(ok, 50));
    expect(b.asked).toEqual(["camera"]);
  });

  it("the microphone the same, with no card; the LIVE sign stops both; a closed phone forgets every ask", async () => {
    const b = browser();
    const { st, core, cards } = await phone(b);
    const attachMic = vi.spyOn(core, "attachMic");
    core.useMedia("mic", true);
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(st.getState().asks).toMatchObject({ camera: { state: "live" }, mic: { state: "live" } });
    });
    expect(attachMic.mock.calls[0]?.[1]).toBe("Fake Mic");
    expect(cards.mock.calls.every((c) => c[0] === CARDS.asking || c[0].length === 0)).toBe(true);
    st.getState().stopLive();
    expect(st.getState().asks).toMatchObject({ camera: { state: "declined" }, mic: { state: "declined" } });
    expect(b.opened.every((o) => o.s.stopped())).toBe(true);
    st.getState().closePhone();
    expect(st.getState().asks).toMatchObject({
      camera: { state: "idle", inUse: false },
      mic: { state: "idle", inUse: false },
    });
  });

  it("a phone that keeps the test card is never asked for", async () => {
    const b = browser();
    const core = createMockCore({ tickMs: 20 });
    const deps = { ...fakeDeps(), media: b.media };
    const st = createAppStore(core, deps);
    await st.getState().start();
    st.getState().setDraft({ camera: "pattern", mic_file: "" });
    await st.getState().powerOn(KEY);
    await running({ core, store: st, deps });
    core.useMedia("camera", true);
    core.useMedia("mic", true);
    await new Promise((ok) => setTimeout(ok, 50));
    expect(b.asked).toEqual([]);
    expect(st.getState().asks.camera.state).toBe("idle");
  });

  it("the desktop's own question, the first time: Allow kept with the phone, its camera named to the core then and after", async () => {
    const core = createMockCore({ tickMs: 20 });
    const hostCamera = vi.fn<(name: string | null) => void>();
    const hostMic = vi.fn<(name: string | null) => void>();
    const host: Core = {
      ...core,
      ready: async (): Promise<CoreInfo> => {
        const info = await core.ready();
        return { ...info, capabilities: [...info.capabilities, "host_capture"] };
      },
      devices: () => Promise.resolve({ cameras: ["USB Cam"], mics: ["USB Mic"], error: null }),
      hostCamera,
      hostMic,
    };
    const { st, cards } = await phone(browser(), core, host);
    expect(st.getState().phone?.options).toMatchObject({ camera_access: "", mic_access: "" });
    core.useMedia("camera", true);
    // the app's own question (its dialog), nothing opened meanwhile, the card saying so
    await vi.waitFor(() => {
      expect(st.getState().asks.camera).toMatchObject({ state: "asking", prompt: true });
    });
    expect(hostCamera).not.toHaveBeenCalled();
    expect(cards.mock.calls.at(-1)?.[0]).toEqual(CARDS.asking);
    st.getState().answerAccess("camera", true);
    await vi.waitFor(() => {
      expect(hostCamera).toHaveBeenCalledWith("USB Cam");
    });
    expect(st.getState().asks.camera.state).toBe("live");
    // the answer kept with the phone, as Configuration and Status show it
    expect(st.getState().phone?.options.camera_access).toBe("allow");
    vi.useFakeTimers();
    core.useMedia("camera", false);
    vi.advanceTimersByTime(RELEASE_MS + 10);
    expect(hostCamera).toHaveBeenLastCalledWith(null);
    vi.useRealTimers();
    // allowed: the next use opens it with no question
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(hostCamera).toHaveBeenLastCalledWith("USB Cam");
    });
    expect(st.getState().asks.camera.prompt).toBe(false);
  });

  it("the desktop's camera counts as blocked once the phone ran on without it, not while the system opens it", async () => {
    const core = createMockCore({ tickMs: 20 });
    const hostCamera = vi.fn<(name: string | null) => void>();
    const host: Core = {
      ...core,
      ready: async (): Promise<CoreInfo> => {
        const info = await core.ready();
        return { ...info, capabilities: [...info.capabilities, "host_capture"] };
      },
      devices: () => Promise.resolve({ cameras: ["USB Cam"], mics: [], error: null }),
      hostCamera,
      hostMic: vi.fn(),
    };
    const { st, cards } = await phone(browser(), core, host);
    // the phone's status as the core sends it, a look apart
    const statuses = (n: number) => {
      for (let i = 0; i < n; i++) {
        core.hear(0);
        vi.advanceTimersByTime(HOST_LOOK_MS);
      }
    };
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(st.getState().asks.camera).toMatchObject({ state: "asking", prompt: true });
    });
    vi.useFakeTimers();
    st.getState().answerAccess("camera", true);
    await vi.waitFor(() => {
      expect(hostCamera).toHaveBeenLastCalledWith("USB Cam");
    });
    // the system takes a minute to open it: the core says nothing meanwhile
    vi.advanceTimersByTime(60_000);
    expect(st.getState().asks.camera.state).toBe("live");
    expect(cards.mock.calls.at(-1)?.[0]).toEqual([]);
    // the phone runs on without it: blocked, after the time it has
    statuses(HOST_START_MS / HOST_LOOK_MS - 1);
    expect(st.getState().asks.camera.state).toBe("live");
    statuses(1);
    expect(st.getState().asks.camera).toMatchObject({ state: "denied", reason: "blocked" });
    expect(cards.mock.calls.at(-1)?.[0]).toEqual(CARDS.blockedHost);
    expect(hostCamera).toHaveBeenLastCalledWith(null);
  });

  /** A phone on a host whose system asks the person itself, its cameras and microphone named to the core. */
  async function androids() {
    const core = createMockCore({ tickMs: 20 });
    const named: string[] = [];
    const name = (kind: LiveKind) => (device: string | null) => {
      named.push(`${kind} ${device ?? "-"}`);
    };
    const host: Core = {
      ...core,
      ready: async (): Promise<CoreInfo> => {
        const info = await core.ready();
        return { ...info, capabilities: [...info.capabilities, "host_capture", "host_asks"] };
      },
      devices: () =>
        Promise.resolve({ cameras: ["Back camera", "Front camera"], mics: ["Default microphone"], error: null }),
      hostCamera: name("camera"),
      hostMic: name("mic"),
    };
    const focusLost = vi.spyOn(host, "focusLost");
    return { ...(await phone(browser(), core, host)), named, focusLost };
  }

  it("a system that asks itself: its question alone, then the camera; no answer kept with the phone", async () => {
    const { st, core, cards, named, focusLost } = await androids();
    expect(named).toEqual([]);
    const let0 = focusLost.mock.calls.length;
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(named).toEqual(["camera Back camera"]);
    });
    // never the page's own question beside the system's
    expect(st.getState().asks.camera.prompt).toBe(false);
    core.emitRight("camera", "asked");
    expect(st.getState().asks.camera).toMatchObject({ state: "asking", prompt: false });
    expect(cards.mock.calls.at(-1)?.[0]).toEqual(CARDS.asking);
    // a key held as the question comes is let go of
    expect(focusLost.mock.calls.length).toBe(let0 + 1);
    vi.useFakeTimers();
    // however long the person reads it, the camera does not count as failed
    for (let i = 0; i < (2 * HOST_START_MS) / HOST_LOOK_MS; i++) {
      core.hear(0);
      vi.advanceTimersByTime(HOST_LOOK_MS);
    }
    expect(st.getState().asks.camera.state).toBe("asking");
    core.emitRight("camera", "given");
    expect(st.getState().asks.camera.state).toBe("live");
    expect(cards.mock.calls.at(-1)?.[0]).toEqual([]);
    expect(st.getState().phone?.options.camera_access).toBe("");
    // allowed, and it gives no picture: the device's fault, not the permission's
    for (let i = 0; i < HOST_START_MS / HOST_LOOK_MS; i++) {
      core.hear(0);
      vi.advanceTimersByTime(HOST_LOOK_MS);
    }
    expect(st.getState().asks.camera).toMatchObject({ state: "denied", reason: "failed" });
    expect(cards.mock.calls.at(-1)?.[0]).toEqual(CARDS.failed);
    expect(named.at(-1)).toBe("camera -");
  });

  it("a system that asks itself, refused: blocked, not asked again by itself, asked once more by the person", async () => {
    const { st, core, cards, named } = await androids();
    core.useMedia("camera", true);
    await vi.waitFor(() => {
      expect(named).toEqual(["camera Back camera"]);
    });
    core.emitRight("camera", "asked");
    core.emitRight("camera", "refused");
    expect(st.getState().asks.camera).toMatchObject({ state: "denied", reason: "blocked" });
    expect(cards.mock.calls.at(-1)?.[0]).toEqual(CARDS.blockedHost);
    expect(named).toEqual(["camera Back camera", "camera -"]);
    core.useMedia("camera", false);
    core.useMedia("camera", true);
    await new Promise((ok) => setTimeout(ok, 50));
    expect(named.length).toBe(2);
    st.getState().allowAsked("camera");
    await vi.waitFor(() => {
      expect(named.at(-1)).toBe("camera Back camera");
    });
    // the test card chosen while the system still asks: a late yes opens nothing
    core.emitRight("camera", "asked");
    st.getState().declineAsked("camera");
    core.emitRight("camera", "given");
    expect(st.getState().asks.camera.state).toBe("declined");
    expect(st.getState().live.camera.attached).toBeNull();
  });

  it("a system that asks itself, for a microphone the person switched on: a no is said, and the phone's own stays", async () => {
    const { st, core, named } = await androids();
    st.getState().changeRunning({ mic_file: "" });
    st.getState().switchLive("mic", "Default microphone");
    core.emitRight("mic", "asked");
    expect(st.getState().asks.mic.state).toBe("idle");
    core.emitRight("mic", "refused");
    expect(named.at(-1)).toBe("mic -");
    expect(st.getState().live.mic.attached).toBeNull();
    expect(st.getState().message).toMatchObject({
      text: "Microphone access is blocked. Allow it in Windows Settings › Privacy & security › Microphone.",
      error: true,
    });
  });

  it("the desktop's own question, Don't allow: kept with the phone, the test sound, no bar and the LIVE sign off", async () => {
    const core = createMockCore({ tickMs: 20 });
    const hostMic = vi.fn<(name: string | null) => void>();
    const host: Core = {
      ...core,
      ready: async (): Promise<CoreInfo> => {
        const info = await core.ready();
        return { ...info, capabilities: [...info.capabilities, "host_capture"] };
      },
      devices: () => Promise.resolve({ cameras: [], mics: ["USB Mic"], error: null }),
      hostCamera: vi.fn(),
      hostMic,
    };
    const { st } = await phone(browser(), core, host);
    core.useMedia("mic", true);
    await vi.waitFor(() => {
      expect(st.getState().asks.mic).toMatchObject({ state: "asking", prompt: true });
    });
    st.getState().answerAccess("mic", false);
    expect(st.getState().phone?.options.mic_access).toBe("deny");
    expect(st.getState().asks.mic).toMatchObject({ state: "declined", prompt: false, answered: true });
    expect(hostMic).not.toHaveBeenCalledWith("USB Mic");
    expect(st.getState().live.mic.attached).toBeNull();
    // a phone whose answer is kept so: no question the next time either (its kept answer read when it uses it)
    core.useMedia("mic", false);
    st.getState().detachLive();
    core.useMedia("mic", true);
    await vi.waitFor(() => {
      expect(st.getState().asks.mic).toMatchObject({ state: "declined", answered: true });
    });
    expect(hostMic).not.toHaveBeenCalledWith("USB Mic");
  });
});
