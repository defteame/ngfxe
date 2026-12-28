// SPDX-License-Identifier: MPL-2.0
// The adapter over `@ngfxe/core`, on the package's own mock (the core's client shapes without wasm).

import { FAMILIES, WEB_DEFAULT_KEYS, type NgfxeCore, type DspMode, type ImportResult } from "@ngfxe/core";
import { MOCK_KEYS, MockCore } from "@ngfxe/core/mock";
import { afterEach, describe, expect, it, vi } from "vitest";

import { createAppStore } from "../store/store";
import { fakeDeps } from "../test/harness";
import type { Skin, SkinView } from "./types";
import { keymapInfo, shortcutsOf } from "./bindings";
import { adaptCore, photoUrl, pictureBlob, SKIN_FILE_MS } from "./wasm";
import { diag } from "../shared/lib/diag";

const made: NgfxeCore[] = [];
/** A family the page offers apart, as the build lists it. */
const FAMILY = FAMILIES[0]?.name ?? "";

function ng(): NgfxeCore {
  const c = new MockCore({ macos: false });
  made.push(c);
  return c;
}

afterEach(() => {
  for (const c of made.splice(0)) c.dispose();
});

describe("the adapter over @ngfxe/core's mock", () => {
  it("says what the core is: the mock, drawing and dimming the screen itself", async () => {
    const core = adaptCore(ng(), { kind: "mock", links: "none" });
    const info = await core.ready();
    expect(info).toMatchObject({ kind: "mock", dims: true, persisted: null, links: "none" });
    expect(info.storage).toMatch(/mock/);
  });

  it("asks the browser it is given what a running phone needs, and none where it is given none", () => {
    const lacks = {
      // a worker's constructor (an arrow function is none) that reads its options' type, then refuses the address
      Worker: function (_url: string, options: { type?: string }): never {
        throw new Error(`refused (${options.type ?? ""})`);
      },
      WebAssembly: { validate: () => true },
    };
    const core = adaptCore(ng(), { kind: "wasm", links: "", browser: lacks });
    expect(core.phoneLacks?.()).toBe(
      "This browser cannot run a phone: it has no OffscreenCanvas (a canvas a worker draws on), which came in " +
        "Chrome 69, Edge 79, Firefox 105 and Safari 16.4.",
    );
    const has = {
      ...lacks,
      OffscreenCanvas: Object,
      HTMLCanvasElement: { prototype: { transferControlToOffscreen: Object } },
    };
    expect(adaptCore(ng(), { kind: "wasm", links: "", browser: has }).phoneLacks?.()).toBeNull();
    expect(adaptCore(ng(), { kind: "wasm", links: "" }).phoneLacks).toBeUndefined();
  });

  it("lists the core's flash images, opens its phone, and turns its tagged events into the app's", async () => {
    const core = adaptCore(ng(), { kind: "mock", links: "" });
    await core.ready();
    const lib = await core.library();
    expect(lib.images.map((i) => i.key)).toEqual([MOCK_KEYS.phone, MOCK_KEYS.broken]);
    const seen: [string, unknown][] = [];
    core.on("opened", (o) => seen.push(["opened", o.face.lcd_w]));
    core.on("state", (s) => seen.push(["state", s]));
    core.on("status", (s) => {
      if (!seen.some(([n]) => n === "status")) seen.push(["status", s.powered]);
    });
    await expect(core.open(MOCK_KEYS.broken, lib.defaults)).rejects.toThrow(/cannot run/);
    const face = await core.open(MOCK_KEYS.phone, lib.defaults);
    expect(face.skins).toEqual([]);
    expect(seen).toContainEqual([
      "state",
      { refused: ["This flash image cannot run: not a flash image this machine runs."] },
    ]);
    expect(seen).toContainEqual(["opened", 128]);
    expect(seen).toContainEqual(["state", "running"]);
    expect(seen).toContainEqual(["status", true]);
    core.closePhone();
    expect(seen.at(-1)).toEqual(["state", "closed"]);
  });

  it("gives the key map's words and the shortcuts in the order of record", async () => {
    const n = ng();
    const core = adaptCore(n, { kind: "mock", links: "" });
    await core.ready();
    const info = await core.keymap();
    expect(info.bindings["*"]).toEqual(expect.arrayContaining(["NumpadMultiply"]));
    expect(info.bound).toBe(WEB_DEFAULT_KEYS.keys.length);
    expect(info.path).toBe(WEB_DEFAULT_KEYS.source);
    const sc = core.shortcuts();
    expect(sc.map((s) => s.command)).toEqual(shortcutsOf(WEB_DEFAULT_KEYS).map((s) => s.command));
    expect(sc.find((s) => s.command === "pause")?.keys).toEqual(expect.arrayContaining(["Alt+Shift+P", "Ctrl+Space"]));
    expect(sc.find((s) => s.command === "close")?.keys).toEqual(["Alt+Shift+X"]);
    expect(keymapInfo(WEB_DEFAULT_KEYS, null).text).toBe("");
    // the editor's check as the text is typed: neither written nor used
    expect(await core.checkKeymap(["[keys]", "Numpad5 = 5", ""].join("\n"))).toMatchObject({
      errors: [],
      bound: WEB_DEFAULT_KEYS.keys.length,
    });
    // a skin's manifest checked by the core, the board asked for passed on (the mock's check finds nothing)
    expect(await core.skinCheck("{}", "rh20-0901")).toEqual({ findings: [], board: "rh20-0901", views: [] });
    // outlines imported from an SVG drawing and exported as one, by the core (the mock's reads no drawing)
    expect(await core.skinImportSvg("{}", "grey/front", "<svg/>", [600, 1400])).toMatchObject({ manifest: "{}" });
    expect((await core.skinExportSvg("{}", "grey/front", [600, 1400])).svg).toContain('viewBox="0 0 600 1400"');
    const text = await core.builtinKeymap();
    expect(text).toMatch(/^; SPDX-License-Identifier: MPL-2.0\n/);
    expect(text).toContain("\n[keys.web]\n");
    expect(text).toContain("Alt+Shift+P = pause");
    expect(text).not.toContain("\r");
  });

  it("forwards keys through the core's rule: NumpadMultiply is the phone's *, Alt+Shift+P a shortcut", async () => {
    const n = ng();
    const core = adaptCore(n, { kind: "mock", links: "" });
    const lib = await core.library();
    await core.open(MOCK_KEYS.phone, lib.defaults);
    expect(core.keyboard({ code: "NumpadMultiply", down: true, repeat: false, textFocus: false })).toEqual({
      prevent: true,
      shortcut: null,
    });
    const star = n.face?.names.indexOf("*") ?? -1;
    expect(n.status?.keys_down).toEqual([star]);
    core.keyboard({ code: "NumpadMultiply", down: false, repeat: false, textFocus: false });
    // a key-down while a text field has the keyboard is not the phone's, and not kept from the browser
    expect(core.keyboard({ code: "Digit5", down: true, repeat: false, textFocus: true })).toEqual({
      prevent: false,
      shortcut: null,
    });
    core.keyboard({ code: "Digit5", down: false, repeat: false, textFocus: true });
    core.keyboard({ code: "AltLeft", down: true, repeat: false, textFocus: false });
    core.keyboard({ code: "ShiftLeft", down: true, repeat: false, textFocus: false });
    expect(core.keyboard({ code: "KeyP", down: true, repeat: false, textFocus: false })).toEqual({
      prevent: true,
      shortcut: "pause",
    });
    core.focusLost();
    core.command({ cmd: "pause" });
    expect(n.status?.paused).toBe(true);
  });

  it("attaches a canvas once and rescales the display", () => {
    const n = ng();
    const attach = vi.spyOn(n, "attachDisplay");
    const set = vi.spyOn(n, "setDisplay");
    const core = adaptCore(n, { kind: "mock", links: "" });
    const c = document.createElement("canvas");
    core.displayScale(3);
    core.attachDisplay(c);
    core.attachDisplay(c);
    expect(attach).toHaveBeenCalledTimes(1);
    expect(attach).toHaveBeenCalledWith(c, { scale: 3, dim: true, margin: 0, plain: false, strength: 100 });
    core.displayScale(4, 34);
    expect(set).toHaveBeenLastCalledWith({ scale: 4, dim: true, margin: 34, plain: false, strength: 100 });
    core.displayScale(4, 34, true, 150);
    expect(set).toHaveBeenLastCalledWith({ scale: 4, dim: true, margin: 34, plain: true, strength: 150 });
    core.displayScale(4);
    expect(set).toHaveBeenLastCalledWith({ scale: 4, dim: true, margin: 0, plain: false, strength: 100 });
  });

  it("gives the core a canvas for each of the phone's other displays, once, at the display's own pixels", async () => {
    const n = ng();
    const attach = vi.spyOn(n, "attachDisplay");
    const set = vi.spyOn(n, "setDisplay");
    const core = adaptCore(n, { kind: "mock", links: "" });
    const [main, cover] = [document.createElement("canvas"), document.createElement("canvas")];
    core.displayScale(3);
    core.attachDisplay(main);
    // mounted twice, as React's development mode does: handed over once
    core.attachSubDisplay?.(1, cover)();
    core.attachSubDisplay?.(1, cover);
    expect(attach.mock.calls.slice(1)).toEqual([[cover, { display: 1, scale: 1, dim: true }]]);
    // the size is the main one's
    set.mockClear();
    core.displayScale(4);
    expect(set).toHaveBeenCalledTimes(1);
    // a phone with no display light: neither is dimmed
    const dark = { lights: [{ kind: "keypad" }] } as unknown as Awaited<ReturnType<NgfxeCore["open"]>>;
    vi.spyOn(n, "open").mockResolvedValue(dark);
    await core.open("phone:a", (await n.library()).defaults);
    expect(set.mock.calls.slice(1)).toEqual([
      [{ scale: 4, dim: false, margin: 0, plain: false, strength: 100 }],
      [{ display: 1, dim: false }],
    ]);
  });

  it("draws undimmed the screen of a phone whose board names no display light, and dims one that does", async () => {
    const n = ng();
    const set = vi.spyOn(n, "setDisplay");
    const faceWith = (lights: { kind: string }[]) => ({ lights }) as unknown as Awaited<ReturnType<NgfxeCore["open"]>>;
    const open = vi.spyOn(n, "open").mockResolvedValue(faceWith([{ kind: "keypad" }]));
    const core = adaptCore(n, { kind: "mock", links: "" });
    const defaults = (await n.library()).defaults;
    core.attachDisplay(document.createElement("canvas"));
    await core.open("phone:a", defaults);
    expect(set).toHaveBeenLastCalledWith({ scale: 1, dim: false, margin: 0, plain: false, strength: 100 });
    open.mockResolvedValue(faceWith([{ kind: "display" }]));
    await core.open("phone:b", defaults);
    expect(set).toHaveBeenLastCalledWith({ scale: 1, dim: true, margin: 0, plain: false, strength: 100 });
  });

  it("saves an exported phone once, from the core's download", async () => {
    const core = adaptCore(ng(), { kind: "mock", links: "" });
    const deps = fakeDeps();
    const store = createAppStore(core, deps);
    await store.getState().start();
    await store.getState().exportPhone(MOCK_KEYS.phone);
    expect(deps.saved).toHaveLength(1);
    expect(deps.saved[0]?.name).toMatch(/\.zip$/);
  });

  it("finds a built-in skin's picture in the app's skins/<package>/, as it is, from a link's page too", () => {
    const skin = { package: "ab-01", id: "main" } as Skin;
    const front = { file: "front.jpg", format: "jpeg" } as SkinView;
    expect(photoUrl(skin, front, "http://127.0.0.1:8431/app/")).toBe("http://127.0.0.1:8431/app/skins/ab-01/front.jpg");
    const cut = { package: "ab-02", id: "blue" } as Skin;
    const view = { file: "blue-front.png", format: "png" } as SkinView;
    expect(photoUrl(cut, view, "http://127.0.0.1:8431/app/")).toBe(
      "http://127.0.0.1:8431/app/skins/ab-02/blue-front.png",
    );
    // every path is the site's own (wherever it is served): relative URLs only
    expect(photoUrl(skin, front, "https://example.org/c/AAAAAAAAAAAAAAAAAAAAAA")).toBe(
      "https://example.org/c/skins/ab-01/front.jpg",
    );
  });

  it("asks an installed skin's picture again where no answer comes, and gives it up after the second ask", async () => {
    vi.useFakeTimers();
    try {
      const n = ng();
      const asked: string[] = [];
      let answers = true;
      vi.spyOn(n, "skinFile").mockImplementation((_id: string, file: string) => {
        asked.push(file);
        // the first answer lost on its way (the desktop's channel can lose one): it never comes; the second does
        return asked.length === 2 && answers
          ? Promise.resolve(new Blob([new Uint8Array([1])]))
          : new Promise<Blob>(() => undefined);
      });
      const core = adaptCore(n, { kind: "mock", links: "" });
      const skin = { package: "e2e-skin", id: "main", installed: true } as Skin;
      const url = core.skinUrl(skin, { file: "front.png", sha256: "aa" } as SkinView);
      await vi.advanceTimersByTimeAsync(SKIN_FILE_MS + 10);
      expect(asked).toEqual(["front.png", "front.png"]);
      await expect(url).resolves.toMatch(/^blob:/);
      // no answer to either: given up at the second ask's time, the photo's failure then the page's to say
      answers = false;
      asked.length = 0;
      const lost = core.skinUrl(skin, { file: "back.png", sha256: "bb" } as SkinView);
      const given = expect(lost).rejects.toThrow(/no answer within/);
      await vi.advanceTimersByTimeAsync(2 * SKIN_FILE_MS + 10);
      await given;
      expect(asked).toEqual(["back.png", "back.png"]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps each ask of an installed skin's picture for a diagnosis: the picture and its bytes, no answer, a refusal in the core's words", async () => {
    vi.useFakeTimers();
    try {
      diag.skinAsks.clear();
      const n = ng();
      let calls = 0;
      vi.spyOn(n, "skinFile").mockImplementation((_id: string, file: string) => {
        calls++;
        if (file === "gone.png") return Promise.reject(new Error("gone.png is not the skin e2e-skin's picture"));
        // the first ask unanswered, the second the picture's three bytes
        return calls === 2
          ? Promise.resolve(new Blob([new Uint8Array([1, 2, 3])]))
          : new Promise<Blob>(() => undefined);
      });
      const core = adaptCore(n, { kind: "mock", links: "" });
      const skin = { package: "e2e-skin", id: "main", installed: true } as Skin;
      const url = core.skinUrl(skin, { file: "front.png", sha256: "aa" } as SkinView);
      await vi.advanceTimersByTimeAsync(SKIN_FILE_MS + 10);
      await url;
      const refused = core.skinUrl(skin, { file: "gone.png", sha256: "cc" } as SkinView);
      await expect(refused).rejects.toThrow(/not the skin/);
      const asks = diag.skinAsks.list();
      expect(asks.map((a) => [a.file, a.outcome])).toEqual([
        ["front.png", "no answer"],
        ["front.png", "blob"],
        ["gone.png", "refused"],
      ]);
      expect(asks[1]).toMatchObject({ package: "e2e-skin", bytes: 3 });
      expect(asks[2]?.words).toBe("gone.png is not the skin e2e-skin's picture");
      expect(asks.every((a) => typeof a.at === "number" && typeof a.ms === "number" && a.ms >= 0)).toBe(true);
      // a picture still awaited: said so
      const pending = core.skinUrl(skin, { file: "front.png", sha256: "dd" } as SkinView);
      expect(diag.skinAsks.list().at(-1)).toMatchObject({ file: "front.png", outcome: "pending" });
      void pending.catch(() => undefined);
    } finally {
      vi.useRealTimers();
    }
  });

  it("says what its way to the core counted in its debug state: nothing over the mock's", () => {
    const core = adaptCore(ng(), { kind: "mock", links: "" });
    expect(core.debugState()).toMatchObject({ transport: null });
  });

  it("remembers a look and passes a probe and a hash through to the core", async () => {
    const n = ng();
    const remember = vi.spyOn(n, "remember");
    const probe = vi.spyOn(n, "probe");
    const core = adaptCore(n, { kind: "mock", links: "" });
    const lib = await core.library();
    const options = { ...lib.defaults, look: "drawn" as const };
    core.remember(MOCK_KEYS.phone, options);
    expect(remember).toHaveBeenCalledWith(MOCK_KEYS.phone, options);
    const image = new Blob([new Uint8Array(4)]);
    const r = await core.probe?.(
      { steps: 10, slice: 0, image: "x.nor", firmware: false, quiet: true, no_hashes: true, no_landmarks: true },
      image,
    );
    expect(probe).toHaveBeenCalledTimes(1);
    // the mock runs no machine: its answer says so, as the core's would say why a probe did not run
    expect(r?.error).toMatch(/runs no machine/);
    const hashed = await core.hash?.("phones/x/media/a.nor");
    expect(hashed?.sha256).toBeNull();
    expect(hashed?.error).toMatch(/keeps no files/);
  });

  it("starts its other module for another DSP, every listener moved to it, and goes back when it does not start", async () => {
    // The machine module or the LLE module, one worker at a time over the same storage
    const asked: DspMode[] = [];
    let refuse: DspMode | null = null;
    const remake = (dsp: DspMode): NgfxeCore => {
      asked.push(dsp);
      const c = new MockCore({ macos: false, dsp });
      made.push(c);
      if (dsp === refuse) vi.spyOn(c, "ready").mockRejectedValue(new Error(`no ${dsp} module here`));
      return c;
    };
    const core = adaptCore(remake("hle"), { kind: "mock", links: "", remake });
    await core.ready();
    const first = made.at(-1);
    const dispose = first ? vi.spyOn(first, "dispose") : null;
    const libs: unknown[] = [];
    core.on("library", (l) => libs.push(l));
    expect(core.dsp()).toBe("hle");
    await core.setDsp?.("lle");
    expect(core.dsp()).toBe("lle");
    expect(asked).toEqual(["hle", "lle"]);
    // the core before is ended; the listener the app gave hears the new one
    expect(dispose).toHaveBeenCalledTimes(1);
    libs.length = 0;
    core.refresh();
    await vi.waitFor(() => {
      expect(libs.length).toBeGreaterThan(0);
    });
    expect((await core.ready()).about.join(" ")).not.toMatch(/LLE module/); // the mock names no module
    // the other module does not start: the one before is started again, and the app told why
    refuse = "hle";
    await expect(core.setDsp?.("hle")).rejects.toThrow(/no hle module here/);
    expect(core.dsp()).toBe("lle");
    expect(asked).toEqual(["hle", "lle", "hle", "lle"]);
    // the same DSP again is nothing to do
    await core.setDsp?.("lle");
    expect(asked).toHaveLength(4);
  });

  it("ends what the core before said of a silent storage, as another takes its place", async () => {
    const remake = (dsp: DspMode): NgfxeCore => {
      const c = new MockCore({ macos: false, dsp });
      made.push(c);
      return c;
    };
    const core = adaptCore(remake("hle"), { kind: "mock", links: "", remake });
    await core.ready();
    const said: boolean[] = [];
    core.on("storageSilent", (silent) => said.push(silent));
    const events = Reflect.get(made.at(-1) ?? {}, "events") as { emit: (type: string, e: unknown) => void };
    events.emit("storage_silent", { type: "storage_silent", silent: true });
    expect(said).toEqual([true]);
    await core.setDsp?.("lle");
    expect(said).toEqual([true, false]);
  });
});

describe("a core that is gone", () => {
  it("has another in its place once its phone is closed, and the phone opens there again", async () => {
    const asked: [DspMode, string | null][] = [];
    const remake = (dsp: DspMode, family: string | null): NgfxeCore => {
      asked.push([dsp, family]);
      const c = new MockCore({ macos: false, dsp });
      made.push(c);
      return c;
    };
    const core = adaptCore(remake("lle", FAMILY), {
      kind: "mock",
      links: "",
      remake,
      family: FAMILY,
      families: [FAMILY],
    });
    await core.ready();
    const { defaults } = await core.library();
    const died: string[] = [];
    const states: unknown[] = [];
    core.on("dead", (why) => died.push(why));
    core.on("state", (s) => states.push(s));
    await core.open(MOCK_KEYS.phone, defaults);
    // its module panics: it says so and answers nothing any more
    const first = made.at(-1);
    if (!first) throw new Error("no core");
    vi.spyOn(first, "open").mockRejectedValue(new Error("the core panicked: a test"));
    const events = Reflect.get(first, "events") as { emit: (type: string, e: unknown) => void };
    events.emit("dead", { type: "dead", message: "the core panicked: a test" });
    expect(died).toEqual(["the core panicked: a test"]);
    // none is made before the person closes the phone or starts it again
    expect(asked).toHaveLength(1);
    core.closePhone();
    expect(asked).toEqual([
      ["lle", FAMILY],
      ["lle", FAMILY],
    ]);
    states.length = 0;
    // the phone opens in the new one, which the listeners hear; the old one's end is no news
    await core.open(MOCK_KEYS.phone, defaults);
    expect(states).toContain("running");
    expect(died).toHaveLength(1);
    // a phone closed in a core that runs has no other made
    core.closePhone();
    expect(asked).toHaveLength(2);
  });
});

describe("a switch of module while an import is in flight", () => {
  it("lets the import answer first, so the core's end refuses no import that is done (a family's phone instance)", async () => {
    // A phone instance's zip whose phone is a family's: its library lands before the import's answer, and the store
    // starts the family's module from that library (`noteFamily`)
    const remake = (dsp: DspMode): NgfxeCore => {
      const c = new MockCore({ macos: false, dsp });
      made.push(c);
      return c;
    };
    const core = adaptCore(remake("hle"), { kind: "mock", links: "", remake, families: [FAMILY] });
    await core.ready();
    const first = made.at(-1);
    if (!first) throw new Error("no core");
    // the import's answer held until the test lets it go; the core's end refuses it, as the real core's does
    let answer: (r: ImportResult) => void = () => undefined;
    let refuse: (e: Error) => void = () => undefined;
    vi.spyOn(first, "import").mockReturnValue(
      new Promise<ImportResult>((ok, no) => {
        answer = ok;
        refuse = no;
      }),
    );
    const dispose = vi.spyOn(first, "dispose").mockImplementation(() => {
      refuse(new Error("the core was ended"));
    });
    const errors = vi.spyOn(console, "error").mockImplementation(() => undefined);
    try {
      core.importFiles([], "images");
      const switching = core.setFamily?.(FAMILY);
      await new Promise((ok) => setTimeout(ok, 30));
      // the core before is not ended while the import is in flight
      expect(dispose).not.toHaveBeenCalled();
      expect(core.family?.()).toBeNull();
      answer({ report: { images: 0, phones: 1, left_out: [], notes: [] }, paths: [] });
      await switching;
      // then the family's module, and no import said to have failed
      expect(dispose).toHaveBeenCalledTimes(1);
      expect(core.family?.()).toBe(FAMILY);
      expect(errors).not.toHaveBeenCalled();
    } finally {
      errors.mockRestore();
    }
  });
});

describe("an installed picture's bytes", () => {
  it("are an SVG image's where the view's picture is a drawing, and as they came otherwise", async () => {
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 1 1"/>';
    const untyped = new Blob([svg]);
    const drawn = pictureBlob(untyped, { format: "svg" });
    expect(drawn.type).toBe("image/svg+xml");
    expect(await drawn.text()).toBe(svg);
    const typed = new Blob([svg], { type: "image/svg+xml" });
    expect(pictureBlob(typed, { format: "svg" })).toBe(typed);
    const photo = new Blob([new Uint8Array([1, 2, 3])], { type: "image/webp" });
    expect(pictureBlob(photo, { format: "webp" })).toBe(photo);
    // by its file's name where no view is at hand (a card's picture, the editor's)
    expect(pictureBlob(untyped, "front.svg").type).toBe("image/svg+xml");
    expect(pictureBlob(untyped, "FRONT.SVG").type).toBe("image/svg+xml");
    expect(pictureBlob(photo, "front.webp")).toBe(photo);
  });
});

describe("the storage's persistence", () => {
  it("starts on the browser's own word, asking no one: Firefox asks the person, and a start that waited never ended", async () => {
    const n = ng();
    const asked = vi.spyOn(n, "persist").mockReturnValue(new Promise<boolean>(() => undefined));
    vi.spyOn(n, "persisted").mockResolvedValue(false);
    const info = await adaptCore(n, { kind: "wasm", links: "" }).ready();
    expect(info.persisted).toBe(false);
    expect(asked).not.toHaveBeenCalled();
  });

  it("asks the browser when the store says so, and gives its answer; the mock's page asks nothing", async () => {
    const n = ng();
    const asked = vi.spyOn(n, "persist").mockResolvedValue(true);
    const core = adaptCore(n, { kind: "wasm", links: "" });
    expect(core.debugState()).toMatchObject({ storage_asks: 0 });
    await expect(core.askStorage?.()).resolves.toBe(true);
    expect(asked).toHaveBeenCalledTimes(1);
    // the drivers' count of the page's asks (the e2e tests: none as the page loads, one at the first phone made)
    expect(core.debugState()).toMatchObject({ storage_asks: 1 });
    const m = ng();
    const mockAsked = vi.spyOn(m, "persist");
    const mock = adaptCore(m, { kind: "mock", links: "" });
    expect((await mock.ready()).persisted).toBeNull();
    await expect(mock.askStorage?.()).resolves.toBeNull();
    expect(mockAsked).not.toHaveBeenCalled();
  });
});
