// SPDX-License-Identifier: MPL-2.0
// This device's camera and microphone in the store, over the demo core and a fake browser.

import { describe, expect, it, vi } from "vitest";

import { createMockCore } from "../core/mock";
import type { LiveAttached } from "../core/types";
import { fakeDeps, running } from "../test/harness";
import type { LiveDevice, LiveKind, MediaDeps } from "./state";
import { createAppStore } from "./store";

const KEY = "dies/ab12-0100/r3/final.nor";

type FakeStream = MediaStream & { stopped: () => boolean };

/** A stream whose tracks can be stopped (the page's own; the demo core only names it). */
function stream(): FakeStream {
  const stop = vi.fn();
  return {
    getTracks: () => [{ stop }],
    stopped: () => stop.mock.calls.length > 0,
  } as unknown as FakeStream;
}

/** A browser with two cameras and a microphone that allows them, or refuses with `refuse`'s error. */
function browser(refuse: Partial<Record<LiveKind | "open", string>> = {}) {
  const devices: Record<LiveKind, LiveDevice[]> = {
    camera: [
      { id: "c1", label: "Cam One" },
      { id: "c2", label: "Cam Two" },
    ],
    mic: [{ id: "m1", label: "Mic One" }],
  };
  const opened: { kind: LiveKind; id: string; s: FakeStream }[] = [];
  let asked = 0;
  const media: MediaDeps = {
    devices: (kind) => {
      asked++;
      const why = refuse[kind];
      return why ? Promise.reject(new DOMException("refused", why)) : Promise.resolve(devices[kind]);
    },
    open: (kind, id) => {
      if (refuse.open !== undefined) return Promise.reject(new DOMException("in use", refuse.open));
      const s = stream();
      opened.push({ kind, id, s });
      return Promise.resolve(s);
    },
  };
  return { media, opened, asked: () => asked };
}

async function store(refuse: Parameters<typeof browser>[0] = {}) {
  const core = createMockCore({ tickMs: 20 });
  const b = browser(refuse);
  const deps = { ...fakeDeps(), media: b.media };
  const st = createAppStore(core, deps);
  await st.getState().start();
  return { core, st, deps, ...b };
}

describe("your device's camera and microphone (this computer's on the desktop)", () => {
  it("are listed once the browser allowed them, the first chosen, the options' source made live", async () => {
    const { st } = await store();
    expect(st.getState().live.camera.outcome).toBeNull();
    await st.getState().askLive("camera");
    const cam = st.getState().live.camera;
    expect(cam.devices.map((d) => d.label)).toEqual(["Cam One", "Cam Two"]);
    expect(cam.chosen).toBe("c1");
    expect(cam.outcome).toEqual({ text: "Allowed: 2 cameras", error: false });
    expect(st.getState().draft.camera).toBe("live");
    st.getState().chooseLive("camera", "c2");
    expect(st.getState().live.camera.chosen).toBe("c2");
    await st.getState().askLive("mic");
    expect(st.getState().live.mic.outcome).toEqual({ text: "Allowed: 1 microphone", error: false });
    expect(st.getState().draft.mic_file).toBe("live");
  });

  it("say the browser's refusal in its words, and leave the options as they were", async () => {
    const { st } = await store({ camera: "NotAllowedError", mic: "NotFoundError" });
    await st.getState().askLive("camera");
    expect(st.getState().live.camera.outcome?.error).toBe(true);
    expect(st.getState().live.camera.outcome?.text).toBe("Camera blocked: allow it in site settings");
    expect(st.getState().live.camera.outcome?.detail).toBeUndefined();
    expect(st.getState().draft.camera).toBe("ask");
    await st.getState().askLive("mic");
    expect(st.getState().live.mic.outcome?.text).toBe("No microphone is connected");
    expect(st.getState().draft.mic_file).toBe("ask");
  });

  it("are given to the core at Power on, named in the phone's status, taken back and stopped at close", async () => {
    const { st, core, deps, opened } = await store();
    const cam = vi.spyOn(core, "attachCamera");
    const mic = vi.spyOn(core, "attachMic");
    await st.getState().askLive("camera");
    st.getState().chooseLive("camera", "c2");
    await st.getState().askLive("mic");
    await st.getState().powerOn(KEY);
    await running({ core, store: st, deps });
    expect(opened.map((o) => [o.kind, o.id])).toEqual([
      ["camera", "c2"],
      ["mic", "m1"],
    ]);
    expect(cam).toHaveBeenCalledWith(opened[0]?.s, "Cam Two");
    expect(mic.mock.calls[0]?.[1]).toBe("Mic One");
    expect(st.getState().phone?.options).toMatchObject({ camera: "live", mic_file: "live" });
    expect(st.getState().phone?.options).not.toHaveProperty("keep_live_media");
    expect(st.getState().live.camera.attached?.name).toBe("Cam Two");
    expect(st.getState().live.mic.attached?.description).toBe("the demo core hears nothing of it");
    await vi.waitFor(() => {
      expect(st.getState().phone?.status).toMatchObject({ live_camera: "Cam Two", live_mic: "Mic One" });
    });
    expect(opened.some((o) => o.s.stopped())).toBe(false);
    st.getState().closePhone();
    expect(opened.every((o) => o.s.stopped())).toBe(true);
    expect(st.getState().live.camera).toMatchObject({ attached: null, outcome: { text: "Allowed: 2 cameras" } });
    expect(st.getState().live.mic.attached).toBeNull();
  });

  it("a source that ends while the phone runs is said under its choice, and its stream let go", async () => {
    const { st, core, deps, opened } = await store();
    let end: (why: string) => void = () => undefined;
    vi.spyOn(core, "attachCamera").mockImplementation((_s, name) =>
      Promise.resolve<LiveAttached>({
        name,
        description: "",
        detach: () => undefined,
        ended: new Promise((ok) => {
          end = ok;
        }),
      }),
    );
    await st.getState().askLive("camera");
    await st.getState().powerOn(KEY);
    await running({ core, store: st, deps });
    end("the camera's stream ended (unplugged, or its permission withdrawn)");
    await vi.waitFor(() => {
      expect(st.getState().live.camera.attached).toBeNull();
    });
    expect(st.getState().live.camera.outcome).toEqual({
      text: "Camera: the camera's stream ended (unplugged, or its permission withdrawn)",
      error: true,
    });
    expect(opened[0]?.s.stopped()).toBe(true);
  });

  it("a device the browser cannot give at Power on is said, and the phone does not open", async () => {
    const { st } = await store({ open: "NotReadableError" });
    await st.getState().askLive("camera");
    await st.getState().powerOn(KEY);
    expect(st.getState().phone).toBeNull();
    expect(st.getState().message).toEqual({
      text: "The camera is busy: another program has it",
      error: true,
    });
    expect(st.getState().live.camera).toMatchObject({ asking: false, attached: null, outcome: { error: true } });
  });

  it("a live source kept in the options is asked for at Power on; two clicks open one phone", async () => {
    const { st, core, deps, opened, asked } = await store();
    const open = vi.spyOn(core, "open");
    st.getState().setDraft({ camera: "live", mic_file: "live" });
    await Promise.all([st.getState().powerOn(KEY), st.getState().powerOn(KEY)]);
    await running({ core, store: st, deps });
    expect(asked()).toBe(2);
    expect(opened.map((o) => [o.kind, o.id])).toEqual([
      ["camera", "c1"],
      ["mic", "m1"],
    ]);
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("a phone configured with a live camera, started in a browser without one: asked at Start, said, not opened", async () => {
    // a phone whose configuration keeps a live camera and microphone as that alone — no device
    const core = createMockCore({ tickMs: 20 });
    const b = browser({ camera: "NotFoundError" });
    const st = createAppStore(core, { ...fakeDeps(), media: b.media });
    await st.getState().start();
    const phone = "phone:everyday";
    st.getState().saveConfig(phone, { ...st.getState().draft, camera: "live", mic_file: "live" }, "hle");
    await st.getState().startPhone(phone);
    expect(st.getState().draft).toMatchObject({ camera: "live", mic_file: "live" });
    expect(st.getState().phone).toBeNull();
    expect(st.getState().message).toEqual({ text: "No camera is connected", error: true });
    expect(b.opened).toEqual([]);
  });

  it("a page that cannot reach them says so, at the ask and at Power on", async () => {
    const core = createMockCore({ tickMs: 20 });
    const st = createAppStore(core, fakeDeps());
    await st.getState().start();
    await st.getState().askLive("camera");
    const none = { text: "No camera access here", error: true };
    expect(st.getState().live.camera.outcome).toEqual(none);
    st.getState().setDraft({ camera: "live" });
    await st.getState().powerOn(KEY);
    expect(st.getState().phone).toBeNull();
    expect(st.getState().message).toEqual(none);
  });
});
