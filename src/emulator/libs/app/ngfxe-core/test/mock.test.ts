// SPDX-License-Identifier: MPL-2.0
// The mock core: the protocol's shapes and orders without wasm — ready, the library, a phone opened and refused, the
// keys echoed on the screen and in the status, the commands, the display's pixels, downloads, the end; the live sources
// named in the status, the live camera on the screen.

import { afterEach, describe, expect, it, vi } from "vitest";

import { PROTOCOL, type CoreEvents, type NgfxeCore } from "../src/index.ts";
import { MOCK_FACE, MOCK_IMAGES, MOCK_KEYS, MockCore } from "../src/mock/index.ts";
import { patternCamera } from "./synthetic.ts";

const cores: NgfxeCore[] = [];

function mock(): MockCore {
  const c = new MockCore({ macos: false });
  cores.push(c);
  return c;
}

afterEach(() => {
  for (const c of cores.splice(0)) {
    c.dispose();
  }
  vi.useRealTimers();
});

describe("the mock core's ready-made images", () => {
  it("lists a catalogue: one in storage, one to fetch, one another machine made", async () => {
    const c = mock();
    const cat = await c.catalog("https://images.example/x/");
    expect(cat.server).toBe("https://images.example/x/");
    expect(cat.source).toBe("https://images.example/x/manifest.json");
    const rows = cat.groups[0]?.rows ?? [];
    expect(rows.map((r) => [r.id, r.action, r.fits])).toEqual([
      [MOCK_IMAGES.here, "power_on", true],
      [MOCK_IMAGES.fetch, "download", true],
      [MOCK_IMAGES.other, "download", false],
    ]);
    expect(rows[0]?.key).toBe(MOCK_KEYS.phone);
    expect(rows[2]?.note).toMatch(/machine behaviour 1/);
  });

  it("fetches an image in steps, lists its die in the library, and powers it on", async () => {
    const c = mock();
    await c.catalog();
    const seen: string[] = [];
    c.on("image", (e) => seen.push(e.transfer.kind));
    const key = await c.fetchImage(MOCK_IMAGES.fetch);
    expect(key).toBe("dies/mock-0020/r3/final.nor");
    expect(seen).toEqual(["running", "running", "running", "running", "done"]);
    const m = await c.library();
    expect(m.images.some((i) => i.key === key && i.why == null)).toBe(true);
    const row = (await c.catalog()).groups[0]?.rows.find((r) => r.id === MOCK_IMAGES.fetch);
    expect([row?.action, row?.key]).toEqual(["power_on", key]);
    const face = await c.open(key, m.defaults);
    expect(face).toEqual(MOCK_FACE);
    c.close();
    // in storage already: done at once
    expect(await c.fetchImage(MOCK_IMAGES.here)).toBe(MOCK_KEYS.phone);
  });

  it("cancels a download, and refuses an id the registry index lacks", async () => {
    const c = mock();
    await c.catalog();
    const p = c.fetchImage(MOCK_IMAGES.other);
    c.cancelImage(MOCK_IMAGES.other);
    await expect(p).rejects.toMatchObject({ name: "AbortError" });
    await expect(c.fetchImage("nosuch-r3-m2")).rejects.toThrow(/not in the registry index/);
  });
});

describe("the mock core", () => {
  it("answers hello as the core does: ready, the key map, the library", async () => {
    const c = mock();
    const seen: string[] = [];
    for (const t of ["ready", "config", "keys", "library"] as const) {
      c.on(t, () => seen.push(t));
    }
    const r = await c.ready();
    expect(r.protocol).toBe(PROTOCOL);
    expect(seen).toEqual(["ready", "config", "keys", "library"]);
    const m = await c.library();
    expect(m.images.map((i) => i.key)).toEqual([MOCK_KEYS.phone, MOCK_KEYS.broken]);
    expect(m.images.map((i) => i.why == null)).toEqual([true, false]);
    expect(m.panels[0]?.[1].face).toEqual(MOCK_FACE);
    expect(c.keys.keys.some((k) => k.target === "*")).toBe(true);
    // the interface is the real core's: no member tells the mock apart (an app that must knows which it made)
    expect("mock" in c).toBe(false);
  });

  it("opens the phone, refuses the image that cannot run, and says a phone runs already", async () => {
    const c = mock();
    const m = await c.library();
    const states: unknown[] = [];
    c.on("state", (e) => states.push(e.state));
    await expect(c.open(MOCK_KEYS.broken, m.defaults)).rejects.toThrow(/cannot run/);
    const face = await c.open(MOCK_KEYS.phone, m.defaults);
    expect(face.lcd_w).toBe(128);
    expect(c.face).toEqual(MOCK_FACE);
    expect(c.status?.powered).toBe(true);
    await expect(c.open(MOCK_KEYS.phone, m.defaults)).rejects.toThrow(/runs already/);
    expect(states).toEqual([
      { refused: ["This flash image cannot run: not a flash image this machine runs."] },
      "running",
    ]);
    c.close();
    expect(c.face).toBeNull();
    expect(states.at(-1)).toBe("closed");
  });

  it("checks a key map without taking it", async () => {
    const c = mock();
    await c.ready();
    const seen: string[] = [];
    c.on("keymap_checked", (e) => seen.push(e.type));
    const b = await c.checkKeymap("[keys]\nKeyA = 1\n");
    expect(b.errors).toEqual([]);
    expect(seen).toEqual(["keymap_checked"]);
    expect(c.keymapText()).not.toBe("[keys]\nKeyA = 1\n");
  });

  it("keeps a row's options changed while its phone runs", async () => {
    const c = mock();
    const m = await c.library();
    await c.open(MOCK_KEYS.phone, m.defaults);
    c.remember(MOCK_KEYS.phone, { ...m.defaults, look: "drawn" });
    const after = await c.refresh();
    expect(after.options.find(([k]) => k === MOCK_KEYS.phone)?.[1].look).toBe("drawn");
  });

  it("echoes keys: a PC key through the key map, a drawn key by name, the screen and the status", async () => {
    const c = mock();
    const m = await c.library();
    await c.open(MOCK_KEYS.phone, m.defaults);
    const logs: string[] = [];
    c.on("log", (e) => logs.push(...e.lines));
    c.attachDisplay(fakeCanvas(), { scale: 2 });
    const before = c.screen()?.rgba.slice();
    const v = c.keyboard({ code: "NumpadMultiply", down: true });
    expect(v).toEqual({
      prevent: true,
      shortcut: null,
      send: [{ cmd: "key", code: "NumpadMultiply", mods: 0, down: true, repeat: false }],
    });
    const star = MOCK_FACE.names.indexOf("*");
    expect(Math.floor((c.status?.keys_down ?? 0) / 2 ** star) % 2).toBe(1);
    expect(logs.at(-1)).toMatch(/\* down/);
    const after = c.screen();
    expect(after?.width).toBe(256);
    expect(after?.rgba).not.toEqual(before);
    // an OS repeat is no second press; the release lets go
    c.keyboard({ code: "NumpadMultiply", down: true, repeat: true });
    c.keyboard({ code: "NumpadMultiply", down: false });
    expect(c.status?.keys_down).toBe(0);
    expect(logs.filter((l) => l.includes("* down"))).toHaveLength(1);
    // a drawn key by its name, then a blur lets it go
    c.pressKey("5", true);
    expect(c.status?.keys_down).toBe(2 ** MOCK_FACE.names.indexOf("5"));
    c.focusLost();
    expect(c.status?.keys_down).toBe(0);
    // each pointer holds its own key (the core's rule): two hold two, each let go by its own release; two on one key
    // hold it until both let go; a release naming no key lets go of every pointer's
    const [two, nine] = [MOCK_FACE.names.indexOf("2"), MOCK_FACE.names.indexOf("9")];
    c.pressKey(two, true);
    c.pressKey(nine, true);
    expect(c.status?.keys_down).toBe(2 ** two + 2 ** nine);
    c.pressKey(two, false);
    expect(c.status?.keys_down).toBe(2 ** nine);
    c.pressKey(nine, true);
    c.pressKey(nine, false);
    expect(c.status?.keys_down).toBe(2 ** nine);
    c.pressKey(nine, false);
    c.pressKey(nine, false);
    expect(c.status?.keys_down).toBe(0);
    c.pressKey(two, true);
    c.pressKey(nine, true);
    c.command({ cmd: "press", key: null, down: false });
    expect(c.status?.keys_down).toBe(0);
  });

  it("recognises the web's shortcuts and runs the core's own", async () => {
    const c = mock();
    const m = await c.library();
    await c.open(MOCK_KEYS.phone, m.defaults);
    const shortcuts: CoreEvents["shortcut"][] = [];
    c.on("shortcut", (e) => shortcuts.push(e));
    c.keyboard({ code: "AltLeft", down: true });
    c.keyboard({ code: "ShiftLeft", down: true });
    const v = c.keyboard({ code: "KeyP", down: true });
    expect(v.shortcut).toBe("pause");
    expect(shortcuts).toEqual([{ type: "shortcut", name: "pause" }]);
    expect(c.runShortcut("pause")).toBe(true);
    expect(c.status?.paused).toBe(true);
    expect(c.runShortcut("pause")).toBe(true);
    expect(c.status?.paused).toBe(false);
    expect(c.runShortcut("zoom-in")).toBe(false);
  });

  it("obeys the phone's commands: plugs, calls, speed, the battery refused, a screenshot downloaded", async () => {
    const c = mock();
    const m = await c.library();
    await c.open(MOCK_KEYS.phone, m.defaults);
    const notices: CoreEvents["notice"][] = [];
    const downloads: CoreEvents["download"][] = [];
    c.on("notice", (n) => notices.push(n));
    c.on("download", (d) => downloads.push(d));
    c.command({ cmd: "plug", connector: "charger-jack", accessory: "charger" });
    expect(c.status?.charger).toBe(true);
    expect(c.status?.attached).toEqual(["charger", null, "sim-card"]);
    c.command({ cmd: "plug", connector: "sim", accessory: "sim-card" });
    expect(c.status?.sim).toBe("out");
    c.command({ cmd: "call", from: "+123" });
    expect(c.status?.call).toBe("ringing");
    c.command({ cmd: "hangup", from: "" });
    expect(c.status?.call).toBe("none");
    c.command({ cmd: "full_speed", on: true });
    expect(c.status?.fast).toBe(true);
    c.command({ cmd: "battery", percent: 50 });
    expect(notices.at(-1)?.error).toBe(true);
    c.command({ cmd: "screenshot", scale: 2 });
    expect(downloads[0]?.name).toBe("screen-mock.bmp");
    expect(downloads[0]?.blob.size).toBe(54 + 256 * 3 * 256);
    c.command({ cmd: "power" });
    expect(c.status?.powered).toBe(false);
  });

  it("imports files and exports a phone", async () => {
    const c = mock();
    await c.ready();
    const r = await c.import([new File([new Uint8Array(4)], "x.nor")]);
    expect(r.report.images).toBe(1);
    expect((await c.library()).images.some((i) => i.key === "images/x.nor")).toBe(true);
    const cam = await c.import([{ file: new Blob([]), path: "pics/cat.png" }], "camera");
    expect(cam.paths).toEqual(["media/cat.png"]);
    const d = await c.exportPhone(MOCK_KEYS.phone);
    expect(d.name).toBe("Mock_phone.zip");
    await expect(c.exportPhone("nothing")).rejects.toThrow(/Export/);
  });

  it("names its live sources in the status and shows the live camera on its screen", async () => {
    vi.useFakeTimers();
    const c = mock();
    await vi.advanceTimersByTimeAsync(1);
    const m = await c.library();
    // attached before the phone runs: the phone has it from its start
    const cam = await c.attachCamera(patternCamera(64, 48));
    await c.open(MOCK_KEYS.phone, m.defaults);
    expect(c.status?.live_camera).toBe("Pattern camera");
    c.attachDisplay(fakeCanvas(), { scale: 1 });
    await vi.advanceTimersByTimeAsync(300);
    // the pattern's red half at the screen's top left, its blue half at the top right
    const top = c.screen()?.rgba;
    expect([...(top?.subarray(0, 3) ?? [])]).toEqual([255, 0, 0]);
    expect([...(top?.subarray(127 * 4, 127 * 4 + 3) ?? [])]).toEqual([0, 0, 255]);
    const { port1, port2 } = new MessageChannel();
    const mic = await c.attachMic({ name: "Tone", port: port1 });
    expect(c.status?.live_mic).toBe("Tone");
    cam.detach();
    expect(c.status?.live_camera).toBeNull();
    expect(await cam.ended).toBe("detached");
    mic.detach();
    expect(c.status?.live_mic).toBeNull();
    port2.close();
  });

  it("ticks its status while a phone runs, and stops when disposed", async () => {
    vi.useFakeTimers();
    const c = mock();
    await vi.advanceTimersByTimeAsync(1);
    const m = await c.library();
    await c.open(MOCK_KEYS.phone, m.defaults);
    const ticks: number[] = [];
    c.on("status", (s) => ticks.push(s.guest_ms));
    await vi.advanceTimersByTimeAsync(1000);
    expect(ticks).toEqual([250, 500, 750, 1000]);
    const dead: string[] = [];
    c.on("dead", (e) => dead.push(e.message));
    c.dispose();
    await vi.advanceTimersByTimeAsync(1000);
    expect(ticks).toHaveLength(4);
    expect(dead).toEqual(["the core was ended"]);
  });
});

/** A canvas-shaped object for the mock (Node has no DOM): the mock sizes it and asks for a 2D context. */
function fakeCanvas(): HTMLCanvasElement {
  return { width: 0, height: 0, getContext: () => null } as unknown as HTMLCanvasElement;
}
