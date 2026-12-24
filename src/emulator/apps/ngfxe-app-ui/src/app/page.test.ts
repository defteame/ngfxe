// SPDX-License-Identifier: MPL-2.0
// The page's own cameras and microphones (`media`), over a fake browser on a phone or a computer: with none chosen the
// back camera is asked for, never required, and it is the one chosen in the list, wherever the browser lists it.

import { afterEach, describe, expect, it, vi } from "vitest";

import { createMockCore } from "../core/mock";
import { RELEASE_MS } from "../store/live";
import { createAppStore } from "../store/store";
import { fakeDeps, running } from "../test/harness";
import { media } from "./page";

const KEY = "dies/ab12-0100/r3/final.nor";

interface FakeCamera {
  id: string;
  label: string;
  /** Which way it faces, where the device says. */
  facing?: "user" | "environment";
}

const FRONT: FakeCamera = { id: "front", label: "Front Camera", facing: "user" };
const BACK: FakeCamera = { id: "back", label: "Back Camera", facing: "environment" };
const TELE: FakeCamera = { id: "tele", label: "Back Telephoto Camera", facing: "environment" };

/** What the page asks of a camera when none is chosen. */
const THE_BACK_ONE = { video: { facingMode: { ideal: "environment" } } };

/** A browser with these cameras (in the order it lists them) and one microphone. It opens the camera a request names,
 *  or the first that faces the way asked, or its first one; a request that no camera meets exactly is refused. */
function browser(cameras: readonly FakeCamera[]) {
  const asked: MediaStreamConstraints[] = [];
  const pick = (want: MediaTrackConstraints): FakeCamera | undefined => {
    const id = (want.deviceId as { exact?: string } | undefined)?.exact;
    if (id !== undefined) return cameras.find((c) => c.id === id);
    const facing = want.facingMode as { ideal?: string; exact?: string } | undefined;
    if (facing?.exact !== undefined) return cameras.find((c) => c.facing === facing.exact);
    return cameras.find((c) => c.facing !== undefined && c.facing === facing?.ideal) ?? cameras[0];
  };
  const track = (label: string, deviceId: string) => {
    let open = true;
    return {
      label,
      stop: () => {
        open = false;
      },
      // a track says its device only while it is open
      getSettings: () => (open ? { deviceId } : {}),
    };
  };
  const mediaDevices = {
    getUserMedia: (c: MediaStreamConstraints) => {
      asked.push(c);
      const cam = c.video === undefined ? undefined : pick(c.video === true ? {} : (c.video as MediaTrackConstraints));
      if (c.video !== undefined && !cam) return Promise.reject(new DOMException("none", "OverconstrainedError"));
      const video = cam ? [track(cam.label, cam.id)] : [];
      const audio = c.audio === undefined ? [] : [track("Bottom Microphone", "m2")];
      return Promise.resolve({
        getTracks: () => [...video, ...audio],
        getVideoTracks: () => video,
        getAudioTracks: () => audio,
      });
    },
    enumerateDevices: () =>
      Promise.resolve([
        { kind: "audioinput", deviceId: "m1", label: "Top Microphone" },
        { kind: "audioinput", deviceId: "m2", label: "Bottom Microphone" },
        ...cameras.map((c) => ({ kind: "videoinput", deviceId: c.id, label: c.label })),
      ]),
  };
  Object.defineProperty(navigator, "mediaDevices", { value: mediaDevices, configurable: true });
  return asked;
}

/** The store over the page's own media, on a browser with these cameras. */
async function page(cameras: readonly FakeCamera[]) {
  const asked = browser(cameras);
  const own = media();
  if (!own) throw new Error("the page has no cameras of its own");
  const core = createMockCore({ tickMs: 20 });
  const deps = { ...fakeDeps(), media: own };
  const store = createAppStore(core, deps);
  await store.getState().start();
  return { asked, core, deps, store };
}

afterEach(() => {
  vi.useRealTimers();
  Reflect.deleteProperty(navigator, "mediaDevices");
});

describe("this device's cameras with none chosen", () => {
  it("a phone that lists its front camera first: the back one is asked for and chosen, until another is", async () => {
    const { asked, deps, store } = await page([FRONT, BACK, TELE]);
    await store.getState().askLive("camera");
    expect(asked).toEqual([THE_BACK_ONE]);
    const cam = store.getState().live.camera;
    expect(cam.devices.map((d) => d.label)).toEqual(["Front Camera", "Back Camera", "Back Telephoto Camera"]);
    expect(cam.chosen).toBe("back");
    // the person's own choice stays, the browser asked again or not
    store.getState().chooseLive("camera", "front");
    await store.getState().askLive("camera");
    expect(store.getState().live.camera.chosen).toBe("front");
    await deps.media.open("camera", "front");
    expect(asked.at(-1)).toEqual({ video: { deviceId: { exact: "front" } } });
  });

  it("a device with one camera gives that one, whichever way it faces", async () => {
    const { asked, store } = await page([FRONT]);
    await store.getState().askLive("camera");
    expect(asked).toEqual([THE_BACK_ONE]);
    expect(store.getState().live.camera).toMatchObject({
      chosen: "front",
      outcome: { text: "Allowed: 1 camera", error: false },
    });
  });

  it("a computer whose cameras face no way it knows of gives its default one", async () => {
    const { asked, store } = await page([
      { id: "c1", label: "Integrated Webcam" },
      { id: "c2", label: "USB Camera" },
    ]);
    await store.getState().askLive("camera");
    expect(asked).toEqual([THE_BACK_ONE]);
    expect(store.getState().live.camera).toMatchObject({ chosen: "c1", outcome: { error: false } });
  });

  it("the phone's own use opens the back one, and again after it was let go", async () => {
    const { asked, core, deps, store } = await page([FRONT, BACK]);
    await store.getState().powerOn(KEY);
    await running({ core, store, deps });
    const live = async () => {
      core.useMedia("camera", true);
      await vi.waitFor(() => {
        expect(store.getState().asks.camera.state).toBe("live");
      });
      expect(store.getState().live.camera.attached?.name).toBe("Back Camera");
    };
    await live();
    vi.useFakeTimers();
    core.useMedia("camera", false);
    vi.advanceTimersByTime(RELEASE_MS + 100);
    vi.useRealTimers();
    expect(store.getState().asks.camera.state).toBe("idle");
    await live();
    expect(asked).toEqual([THE_BACK_ONE, THE_BACK_ONE]);
  });

  it("the microphone is asked for and chosen as before: without the browser's processing, the first listed", async () => {
    const { asked, store } = await page([FRONT, BACK]);
    await store.getState().askLive("mic");
    expect(asked).toEqual([{ audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false } }]);
    expect(store.getState().live.mic.chosen).toBe("m1");
  });
});
