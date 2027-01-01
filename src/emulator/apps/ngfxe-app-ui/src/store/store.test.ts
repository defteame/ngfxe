// SPDX-License-Identifier: MPL-2.0
// The store over the demo core: the launcher's model, the row chosen and its options, Power on and what follows, the
// window's commands, the failure and its recovery, the files in and out.

import { describe, expect, it, vi } from "vitest";

import { createMockCore, type MockOptions } from "../core/mock";
import type { Core, PhoneOptions, PhoneStatus } from "../core/types";
import type { ThemeStage } from "@ngfxe/ui-tokens/theme";
import { DITHER_DEFAULT, DITHER_EXAGGERATION } from "../model/screen/ditherSettings";
import { fakeDeps, handCore, type Harness, reportOf, running, runningStore, started } from "../test/harness";
import { cardOf } from "./phones";
import { diag } from "../shared/lib/diag";
import {
  createAppStore,
  ditherGainOf,
  ditherInUse,
  isLinkLine,
  LOG_TAIL,
  MEDIA_GROUP,
  MENU_SECTIONS,
  menuShown,
  menuOpenOf,
  menuSections,
  NOTICE_MS,
  keptStage,
  offeredStages,
  STAGES,
  stageFor,
  stageOf,
  stripShown,
  tailOf,
} from "./store";

const wait = (ms: number) => new Promise((ok) => setTimeout(ok, ms));

describe("the launcher's state", () => {
  it("starts with the core's library and its first flash image that can run", async () => {
    const { store } = await started();
    const s = store.getState();
    expect(s.phase).toBe("ready");
    expect(s.info?.kind).toBe("demo");
    expect(s.library?.images).toHaveLength(4);
    expect(s.selected).toBe("dies/ab12-0100/r3/final.nor");
    expect(s.draft.keep_state).toBe(true);
    expect(s.shortcuts.find((c) => c.command === "pause")?.keys).toEqual(["Alt+Shift+P", "Ctrl+Space"]);
    expect(s.keymap?.bound).toBeGreaterThan(40);
  });

  it("says plainly when the core cannot start", async () => {
    const core = createMockCore();
    vi.spyOn(core, "ready").mockRejectedValue(new Error("no wasm here"));
    const store = createAppStore(core, fakeDeps());
    await store.getState().start();
    expect(store.getState()).toMatchObject({ phase: "failed", startError: "no wasm here" });
  });

  it("asks the browser to keep its storage at the first phone made, never at the start, and runs whatever it answers", async () => {
    // Firefox asks the person, who may allow, block, or never answer
    for (const answer of [true, false, "none"] as const) {
      const core = createMockCore({ tickMs: 20 });
      const ready = core.ready.bind(core);
      vi.spyOn(core, "ready").mockImplementation(async () => ({ ...(await ready()), persisted: false }));
      const asked = vi.fn(() =>
        answer === "none" ? new Promise<boolean>(() => undefined) : Promise.resolve<boolean>(answer),
      );
      core.askStorage = asked;
      const h = await started({ tickMs: 20 }, core);
      // the phones already kept, listed at the start: no question
      expect(h.store.getState().library?.phones.length).toBeGreaterThan(0);
      expect(asked).not.toHaveBeenCalled();
      // a phone made (a firmware image's Start, then the dialog's): asked once, and the phone runs whatever the answer
      h.store.getState().configureNew("dies/ab12-0100/r3/final.nor");
      h.store.getState().setFlow({ name: "Kept phone" });
      await h.store.getState().createPhone(true);
      await running(h);
      expect(asked).toHaveBeenCalledTimes(1);
      await vi.waitFor(() => {
        expect(h.store.getState().info?.persisted).toBe(answer === "none" ? false : answer);
      });
      // another phone made this visit: not asked again
      h.store.getState().stop(true);
      h.store.getState().configureNew("dies/ab12-0100/r3/final.nor");
      h.store.getState().setFlow({ name: "Second phone" });
      await h.store.getState().createPhone(false);
      await wait(50);
      expect(asked).toHaveBeenCalledTimes(1);
    }
  });

  it("asks nothing of a browser that has promised to keep the storage already", async () => {
    const core = createMockCore({ tickMs: 20 });
    const ready = core.ready.bind(core);
    vi.spyOn(core, "ready").mockImplementation(async () => ({ ...(await ready()), persisted: true }));
    const asked = vi.fn(() => Promise.resolve<boolean>(true));
    core.askStorage = asked;
    const h = await started({ tickMs: 20 }, core);
    h.store.getState().configureNew("dies/ab12-0100/r3/final.nor");
    await h.store.getState().createPhone(false);
    await wait(50);
    expect(asked).not.toHaveBeenCalled();
    expect(h.store.getState().info?.persisted).toBe(true);
  });

  it("shows what the core's host can do, never asking which host it is", async () => {
    // a host that plays the sound itself and keeps the phones in its own folders (the desktop's), and nothing else
    const core = createMockCore();
    const ready = core.ready.bind(core);
    vi.spyOn(core, "ready").mockImplementation(async () => ({
      ...(await ready()),
      capabilities: ["host_audio", "host_files"],
      unavailable: [],
    }));
    const store = createAppStore(core, fakeDeps());
    await store.getState().start();
    const s = store.getState();
    expect(s.info?.capabilities).toEqual(["host_audio", "host_files"]);
    expect(s.content.available).toBe(false);
    await s.askLive("camera");
    expect(store.getState().live.camera.outcome?.error).toBe(true);
  });

  it("makes a new phone with the internet on, through this computer and its own connections where the host has them", async () => {
    const withCaps = async (capabilities: readonly string[]) => {
      const core = createMockCore();
      const ready = core.ready.bind(core);
      vi.spyOn(core, "ready").mockImplementation(async () => ({
        ...(await ready()),
        capabilities: capabilities as Awaited<ReturnType<typeof ready>>["capabilities"],
        unavailable: [],
      }));
      const store = createAppStore(core, fakeDeps());
      await store.getState().start();
      store.getState().configureNew("dies/ab12-0100/r3/final.nor");
      return store.getState().flow.options;
    };
    // the desktop's (this computer's fetcher and sockets), a page with a relay: all on, its pages not converted
    expect(await withCaps(["internet", "relay"])).toMatchObject({
      network: true,
      internet_host: true,
      internet_content: "served",
      poc: true,
      relay: true,
    });
    // a page whose environment names no relay: the operator network's own internet only
    expect(await withCaps([])).toMatchObject({ network: true, internet_host: false, relay: false, poc: true });
    expect(await withCaps([])).not.toHaveProperty("internet");
  });

  it("shows each one's own options and keeps the edits of the one shown", async () => {
    const { store } = await started();
    store.getState().setDraft({ network: false });
    expect(store.getState().draft.network).toBe(false);
    store.getState().select("images/extra-keys.nor");
    expect(store.getState().selected).toBe("images/extra-keys.nor");
    expect(store.getState().draft.network).toBe(true);
    store.getState().setDraft({ network: false });
    store.getState().select("images/extra-keys.nor");
    expect(store.getState().draft.network).toBe(false);
  });

  it("keeps a phone chosen across the library's changes, the page's own choice", async () => {
    const { store } = await started();
    const phone = store.getState().library?.phones[0]?.key ?? "";
    expect(phone).toMatch(/^phone:/);
    store.getState().select(phone);
    store.getState().refresh();
    await wait(5);
    expect(store.getState().selected).toBe(phone);
  });

  it("takes files in and reports, and follows a row that went", async () => {
    const { store } = await started();
    store.getState().importFiles([{ file: new File(["x"], "new.nor"), path: "new.nor" }], "images");
    expect(store.getState().scanning).toBe(true);
    await wait(5);
    expect(store.getState().report).toEqual({ images: 1, phones: 0, left_out: [], notes: [] });
    expect(store.getState().library?.images.some((i) => i.key === "images/new.nor")).toBe(true);
    store.getState().select("images/new.nor");
    store.getState().remove("images/new.nor");
    await wait(5);
    expect(store.getState().library?.images.some((i) => i.key === "images/new.nor")).toBe(false);
    expect(store.getState().selected).toBe("dies/ab12-0100/r3/final.nor");
  });

  it("leaves out what no phone can run, a line each, and sends a skin package picked as an image to the skins", async () => {
    const core = createMockCore({ tickMs: 20 });
    const given = vi.spyOn(core, "importFiles");
    const { store } = await started({ tickMs: 20 }, core);
    const jar = { file: new File(["PK"], "Poly3D.jar"), path: "Poly3D.jar" };
    const mine = { file: new File(["x"], "mine.nor"), path: "mine.nor" };
    const skin = { file: new File(["PK"], "demo.ngfxe-skin"), path: "demo.ngfxe-skin" };
    store.getState().importFiles([jar, mine, skin], "images");
    // the skin package to the skins' own import, the rest to the images'
    expect(given.mock.calls).toEqual([
      [[skin], "skins"],
      [[jar, mine], "images"],
    ]);
    await vi.waitFor(() => {
      expect(store.getState().library?.images.map((i) => i.key)).toContain("images/mine.nor");
    });
    const keys = store.getState().library?.images.map((i) => i.key) ?? [];
    expect(keys).not.toContain("images/Poly3D.jar");
    expect(keys).not.toContain("images/demo.ngfxe-skin");
  });

  it("says each file it left out in the core's words", async () => {
    const { store } = await started();
    store.getState().importFiles(
      [
        { file: new File(["PK"], "Poly3D.jar"), path: "Poly3D.jar" },
        { file: new File(["x"], "mine.nor"), path: "mine.nor" },
      ],
      "images",
    );
    await vi.waitFor(() => {
      expect(store.getState().report).toEqual({
        images: 1,
        phones: 0,
        left_out: [{ name: "Poly3D.jar", why: "a Java app: install it on a running phone (Phone › Install content…)" }],
        notes: [],
      });
    });
  });

  it("asks a build's variants of its files, keeps the one chosen until the files change, and drops a stale answer", async () => {
    const { store } = await started({ tickMs: 5 });
    await store.getState().offerFiles([new File(["x"], "ab12_110.exe")]);
    const asked = store.getState().loadVariants("ab12-0110");
    expect(store.getState().variants["ab12-0110"]).toEqual({ loading: true });
    await asked;
    const listed = store.getState().variants["ab12-0110"];
    expect(
      listed?.loading === false ? listed.entries.map((e) => [e.slug, e.reference, e.kind ?? "standard"]) : [],
    ).toEqual([
      ["0500001", true, "standard"],
      ["0500010", false, "standard"],
      ["0500020", false, "country"],
      ["0500030", false, "operator"],
      ["pack-d", false, "standard"],
    ]);
    store.getState().chooseVariant("ab12-0110", "0500020");
    expect(store.getState().chosenVariant).toEqual({ "ab12-0110": "0500020" });
    store.getState().chooseVariant("ab12-0110", null);
    expect(store.getState().chosenVariant).toEqual({});
    store.getState().chooseVariant("ab12-0110", "0500020");
    // the files changed: the list and the choice go, to be asked again; an answer the change outran is dropped
    const stale = store.getState().loadVariants("ab12-0110");
    store.getState().unofferFile("ab12_110.exe");
    expect(store.getState().variants).toEqual({});
    expect(store.getState().chosenVariant).toEqual({});
    await stale;
    expect(store.getState().variants).toEqual({});
    // with no files of the build, nothing is asked
    await store.getState().loadVariants("ab12-0110");
    expect(store.getState().variants).toEqual({});
  });

  it("stays on the page of a model that files of several models build, and goes to the first from Home", async () => {
    const core = createMockCore({ tickMs: 5 });
    const builds = ["ab12-0100", "cd34-0200"];
    const table = await core.firmware();
    const one = table.models.flatMap((m) => m.builds).slice(0, 1);
    const second = one.map((b) => ({ ...b, build: "cd34-0200" }));
    const models = table.models.map((m) => (m.product === "CD-34" ? { ...m, builds: second } : m));
    core.firmware = () => Promise.resolve({ ...table, models });
    core.firmwareFiles = () =>
      Promise.resolve([
        { path: "both", name: "both", size: 2, what: "a folder with installers", role: "installer" as const, builds },
      ]);
    const { store } = await started({ tickMs: 5 }, core);
    await store.getState().loadSupport();
    const at = () => [
      store.getState().route,
      store.getState().flow.product,
      store.getState().offered.map((f) => f.name),
    ];
    for (const product of ["CD-34", "AB-12"]) {
      store.getState().openModel(product);
      await store.getState().offerFiles([new File(["x"], "both")]);
      expect(at()).toEqual(["model", product, ["both"]]);
      expect(store.getState().modelView[product]).toBe("package");
    }
    store.getState().openModel("CD-34");
    store.getState().goHome();
    await store.getState().offerFiles([new File(["x"], "both")]);
    expect(at()).toEqual(["model", "AB-12", ["both"]]);
  });

  it("puts a picked camera picture and WAV into the options", async () => {
    const { store } = await started();
    store.getState().importFiles([{ file: new File(["x"], "card.png"), path: "card.png" }], "camera");
    expect(store.getState().draft).toMatchObject({ camera: "file", camera_file: "media/card.png" });
    store.getState().importFiles([{ file: new File(["x"], "hello.wav"), path: "hello.wav" }], "mic");
    expect(store.getState().draft.mic_file).toBe("media/hello.wav");
  });

  it("exports a phone as a download, and resets one", async () => {
    const { store, deps } = await started();
    await store.getState().exportPhone("dies/cd34-0200/r1/final.nor");
    expect(deps.saved.map((d) => d.name)).toEqual(["cd34-0200-demo-with-a-photo-.zip"]);
    expect(await store.getState().reset("dies/cd34-0200/r1/final.nor")).toBe(true);
    expect(store.getState().message).toEqual({
      text: "The phone will start afresh from its flash image.",
      error: false,
    });
    await store.getState().exportPhone("nothing");
    expect(store.getState().message).toEqual({ text: "Export: no such phone", error: true });
  });

  it("remembers the mode", async () => {
    const { store, deps } = await started();
    store.getState().setMode("dark");
    expect(deps.stored.get("ngfxe.mode")).toBe("dark");
    const again = createAppStore(createMockCore(), deps);
    expect(again.getState().mode).toBe("dark");
  });

  it("carries a mode kept under its old key (`ngfxe.theme`) over to its own (`ngfxe.mode`)", async () => {
    const { deps } = await started();
    deps.stored.delete("ngfxe.mode");
    deps.stored.set("ngfxe.theme", "light");
    const store = createAppStore(createMockCore(), deps);
    expect(store.getState().mode).toBe("light");
    expect(deps.stored.get("ngfxe.mode")).toBe("light");
    store.getState().setMode("system");
    expect(createAppStore(createMockCore(), deps).getState().mode).toBe("system");
  });

  it("carries a hue kept under its old key (`ngfxe.accent`) over to its own (`ngfxe.hue`)", async () => {
    const { deps } = await started();
    deps.stored.delete("ngfxe.hue");
    deps.stored.set("ngfxe.accent", "emerald");
    const store = createAppStore(createMockCore(), deps);
    expect(store.getState().hue).toBe("emerald");
    expect(deps.stored.get("ngfxe.hue")).toBe("emerald");
  });

  it("gives each phone its stage by the theme's rule: Phone lights where it names the phone and its lights signal; a choice kept for its model", async () => {
    // no phone: the whole app's stage, Minimal unless chosen
    const plain = await started();
    expect(plain.store.getState().stage).toBe("minimal");
    await plain.store.getState().powerOn("dies/cd34-0200/r1/final.nor");
    await running(plain);
    expect(plain.store.getState().stage).toBe("minimal");
    expect(offeredStages(plain.store.getState())).toEqual(["minimal", "dynamic"]);
    // a phone whose face lists lights that signal (the demo board's grips) under the release's rule, which names the
    // RH-37 alone: Minimal by default, Phone lights offered among the three
    const unnamed = await started({ tickMs: 20, lights: "ring" });
    await unnamed.store.getState().powerOn("dies/cd34-0200/r1/final.nor");
    await running(unnamed);
    expect(unnamed.store.getState().stage).toBe("minimal");
    expect(offeredStages(unnamed.store.getState())).toEqual(["minimal", "dynamic", "lights"]);
    // under a theme that names its model: Phone lights
    const h = await started({ tickMs: 20, lights: "ring" }, undefined, {
      stage: { default: "minimal", lights: ["CD-34"] },
    });
    expect(h.store.getState().stage).toBe("minimal");
    await h.store.getState().powerOn("dies/cd34-0200/r1/final.nor");
    await running(h);
    expect(h.store.getState().stage).toBe("lights");
    expect(offeredStages(h.store.getState())).toEqual(["minimal", "dynamic", "lights"]);
    // a choice made while it runs is kept for its model, and nothing for the whole app
    h.store.getState().setStage("dynamic");
    expect(h.store.getState().stage).toBe("dynamic");
    expect(h.deps.stored.get("ngfxe.stage.model.CD-34")).toBe("dynamic");
    expect(h.deps.stored.has("ngfxe.stage")).toBe(false);
    h.store.getState().stop(true);
    expect(h.store.getState().stage).toBe("minimal");
    // with no phone the choice is the whole app's
    h.store.getState().setStage("dynamic");
    expect(h.deps.stored.get("ngfxe.stage")).toBe("dynamic");
    expect(h.store.getState().stage).toBe("dynamic");
  });

  it("shows the running phone's stage by the theme's rule again when the page's theme changes, a model's choice winning", async () => {
    const named: ThemeStage = { default: "minimal", lights: ["CD-34"] };
    const other: ThemeStage = { default: "minimal", lights: [] };
    const h = await started({ tickMs: 20, lights: "ring" }, undefined, { stage: named });
    await h.store.getState().powerOn("dies/cd34-0200/r1/final.nor");
    await running(h);
    expect(h.store.getState().stage).toBe("lights");
    // a theme that does not name it: Minimal, at once
    h.deps.switchTheme(other);
    expect(h.store.getState().stage).toBe("minimal");
    h.deps.switchTheme(named);
    expect(h.store.getState().stage).toBe("lights");
    // a choice kept for its model wins through the switch, either way
    h.store.getState().setStage("dynamic");
    h.deps.switchTheme(other);
    expect(h.store.getState().stage).toBe("dynamic");
    h.deps.switchTheme(named);
    expect(h.store.getState().stage).toBe("dynamic");
  });

  it("chooses a phone's stage by its model's choice, the whole app's, the theme's default", () => {
    const prefs = (kept: Record<string, string>) => (k: string) => kept[k] ?? null;
    // the theme's rule (Monolith's): Minimal, Phone lights on the RH-37 (the 3220)
    const theirs: ThemeStage = { default: "minimal", lights: ["RH-37"] };
    // nothing chosen: the theme's default for the phone
    expect(stageFor(prefs({}), "RH-20", false, theirs)).toBe("minimal");
    expect(stageFor(prefs({}), "RH-37", true, theirs)).toBe("lights");
    // the release's rule is the default theme's: the same
    expect(stageFor(prefs({}), "RH-37", true)).toBe("lights");
    expect(stageFor(prefs({}), "RH-20", false)).toBe("minimal");
    // a face whose lights signal that the theme does not name (the demo board with ?lights=): its default is the
    // theme's, Minimal, not Phone lights
    expect(stageFor(prefs({}), "demo", true, theirs)).toBe("minimal");
    // a product the theme names whose face has no lights that signal: Minimal, never a setting the stage does not offer
    expect(stageFor(prefs({}), "RH-20", false, { default: "minimal", lights: ["RH-20"] })).toBe("minimal");
    // a theme whose default is Screen light, for every phone it does not name for Phone lights
    const lit: ThemeStage = { default: "dynamic", lights: ["RH-37"] };
    expect(stageFor(prefs({}), "RH-20", false, lit)).toBe("dynamic");
    expect(stageFor(prefs({}), "RH-37", true, lit)).toBe("lights");
    // the model's own choice wins; Phone lights only where it has lights
    expect(stageFor(prefs({ "ngfxe.stage.model.RH-37": "dynamic" }), "RH-37", true, theirs)).toBe("dynamic");
    expect(
      stageFor(prefs({ "ngfxe.stage.model.RH-37": "minimal", "ngfxe.stage": "dynamic" }), "RH-37", true, theirs),
    ).toBe("minimal");
    expect(stageFor(prefs({ "ngfxe.stage.model.RH-20": "lights" }), "RH-20", false, theirs)).toBe("minimal");
    // the whole app's: Minimal everywhere; Screen light where the phone's default is Minimal, never over a default of
    // Phone lights (a choice made before that setting was one)
    expect(stageFor(prefs({ "ngfxe.stage": "minimal" }), "RH-37", true, theirs)).toBe("minimal");
    expect(stageFor(prefs({ "ngfxe.stage": "dynamic" }), "RH-20", false, theirs)).toBe("dynamic");
    expect(stageFor(prefs({ "ngfxe.stage": "dynamic" }), "RH-37", true, theirs)).toBe("lights");
    // ... and where the theme names a product whose face does not signal, its default Minimal: Screen light wins there
    expect(
      stageFor(prefs({ "ngfxe.stage": "dynamic" }), "RH-20", false, { default: "minimal", lights: ["RH-20"] }),
    ).toBe("dynamic");
    // no phone: the whole app's choice, else the theme's default
    expect(stageFor(prefs({}), null, false, theirs)).toBe("minimal");
    expect(stageFor(prefs({ "ngfxe.stage": "dynamic" }), null, false, theirs)).toBe("dynamic");
    expect(stageFor(prefs({}), null, false, lit)).toBe("dynamic");
    expect(stageOf(null, lit)).toBe("dynamic");
  });

  it("remembers the dynamic stage's light: 100 % and 100 % unless set, on the sliders' steps", async () => {
    const { store, deps } = await started();
    expect(store.getState().stageLight).toEqual({ strength: 1, saturation: 1 });
    // nothing kept until something is set
    expect(deps.stored.has("ngfxe.stage.strength")).toBe(false);
    store.getState().setStageLight({ strength: 1.5 });
    expect(store.getState().stageLight).toEqual({ strength: 1.5, saturation: 1 });
    expect(deps.stored.get("ngfxe.stage.strength")).toBe("150");
    expect(deps.stored.get("ngfxe.stage.saturation")).toBe("100");
    store.getState().setStageLight({ saturation: 0.333, strength: 9 });
    expect(store.getState().stageLight).toEqual({ strength: 2, saturation: 0.35 });
    expect(createAppStore(createMockCore(), deps).getState().stageLight).toEqual({ strength: 2, saturation: 0.35 });
    // the same value again is no change
    const before = store.getState().stageLight;
    store.getState().setStageLight({ strength: 2 });
    expect(store.getState().stageLight).toBe(before);
    // what is kept and is no percentage reads as today's
    deps.stored.set("ngfxe.stage.strength", "bright");
    deps.stored.set("ngfxe.stage.saturation", "");
    expect(createAppStore(createMockCore(), deps).getState().stageLight).toEqual({ strength: 1, saturation: 1 });
    // the stage's setting is its own: the light's values stay through a change of it
    store.getState().setStage("minimal");
    expect(store.getState().stageLight).toEqual({ strength: 2, saturation: 0.35 });
  });

  it("keeps the skin editor's panels' sizes as their splitters leave them, none until one is dragged", async () => {
    const { store, deps } = await started();
    expect(store.getState().skinPanelSizes).toEqual({ left: null, right: null, skin: null });
    expect(deps.stored.has("ngfxe.skin-editor.structure-width")).toBe(false);
    store.getState().setSkinPanelSize("left", 300.4);
    store.getState().setSkinPanelSize("skin", 180);
    expect(store.getState().skinPanelSizes).toEqual({ left: 300, right: null, skin: 180 });
    expect(deps.stored.get("ngfxe.skin-editor.structure-width")).toBe("300");
    expect(deps.stored.get("ngfxe.skin-editor.skin-part-height")).toBe("180");
    expect(createAppStore(createMockCore(), deps).getState().skinPanelSizes).toEqual({
      left: 300,
      right: null,
      skin: 180,
    });
    // put back: the editor's own again, and nothing kept
    store.getState().setSkinPanelSize("left", null);
    expect(store.getState().skinPanelSizes.left).toBeNull();
    expect(deps.stored.get("ngfxe.skin-editor.structure-width")).toBe("");
    // what is kept and is no size reads as none
    deps.stored.set("ngfxe.skin-editor.properties-width", "wide");
    deps.stored.set("ngfxe.skin-editor.skin-part-height", "-4");
    expect(createAppStore(createMockCore(), deps).getState().skinPanelSizes).toEqual({
      left: null,
      right: null,
      skin: null,
    });
  });

  it("keeps the developer options off unless chosen, and the dither they set — in use only while they are shown", async () => {
    const { store, deps } = await started();
    expect(store.getState().developer).toBe(false);
    expect(store.getState().dither).toEqual(DITHER_DEFAULT);
    expect(ditherInUse(store.getState())).toBe(DITHER_DEFAULT);
    // a dither set while the options are hidden is kept, and not in use
    store.getState().setDither({ kind: "ordered", amount: 1.5 });
    expect(deps.stored.get("ngfxe.dither.kind")).toBe("ordered");
    expect(deps.stored.get("ngfxe.dither.amount")).toBe("150");
    expect(ditherInUse(store.getState())).toBe(DITHER_DEFAULT);
    store.getState().setDeveloper(true);
    expect(deps.stored.get("ngfxe.developer")).toBe("on");
    expect(ditherInUse(store.getState())).toEqual({ kind: "ordered", amount: 1.5 });
    const again = createAppStore(createMockCore(), deps).getState();
    expect([again.developer, again.dither]).toEqual([true, { kind: "ordered", amount: 1.5 }]);
    store.getState().setDeveloper(false);
    expect(deps.stored.get("ngfxe.developer")).toBe("off");
    expect(createAppStore(createMockCore(), deps).getState().developer).toBe(false);
    // today's kind at today's amount is today's dither, whoever set it
    store.getState().setDeveloper(true);
    store.getState().setDither({ kind: "blue", amount: 1 });
    expect(ditherInUse(store.getState())).toBe(DITHER_DEFAULT);
    // an unknown kind kept, an amount out of range: today's kind, the range's end
    deps.stored.set("ngfxe.dither.kind", "sparkle");
    deps.stored.set("ngfxe.dither.amount", "900");
    expect(createAppStore(createMockCore(), deps).getState().dither).toEqual({ kind: "blue", amount: 2 });
  });

  it("has the dither exaggerated and the banding test strip off, never kept, in use only while the options are shown", async () => {
    const { store, deps } = await started();
    const s0 = store.getState();
    expect([s0.ditherExaggerated, s0.bandingStrip]).toEqual([false, false]);
    expect([ditherGainOf(s0), stripShown(s0)]).toEqual([1, false]);
    // asked for while the options are hidden: nothing on the stage
    store.getState().setDitherExaggerated(true);
    store.getState().setBandingStrip(true);
    expect([ditherGainOf(store.getState()), stripShown(store.getState())]).toEqual([1, false]);
    store.getState().setDeveloper(true);
    store.getState().setDitherExaggerated(true);
    store.getState().setBandingStrip(true);
    expect([ditherGainOf(store.getState()), stripShown(store.getState())]).toEqual([DITHER_EXAGGERATION, true]);
    // never kept: nothing written of them, and a page loaded again has them off
    expect([...deps.stored.keys()].filter((k) => /exagger|strip|band/i.test(k))).toEqual([]);
    const again = createAppStore(createMockCore(), deps).getState();
    expect([again.developer, again.ditherExaggerated, again.bandingStrip]).toEqual([true, false, false]);
    // the dither's own setting is not theirs: today's dither stays today's, its kept values untouched
    expect(store.getState().dither).toEqual(DITHER_DEFAULT);
    expect(ditherInUse(store.getState())).toBe(DITHER_DEFAULT);
    // the options hidden: both off (shown again, they start off)
    store.getState().setDeveloper(false);
    expect([store.getState().ditherExaggerated, store.getState().bandingStrip]).toEqual([false, false]);
    store.getState().setDeveloper(true);
    expect([ditherGainOf(store.getState()), stripShown(store.getState())]).toEqual([1, false]);
  });

  it("starts the menu expanded at Actions on a fresh profile, and keeps what is chosen", async () => {
    const h = await started();
    expect(h.store.getState().menu).toEqual({
      panelOpen: true,
      sheetOpen: false,
      toPhone: false,
      at: "panel",
      section: "actions",
      asked: 0,
      group: null,
    });
    // the menu's own, the same for every phone, and the developer's — the last — only while the developer options are
    // shown
    expect(menuSections(false)).toEqual(["actions", "files", "config", "keyboard", "snapshots", "status", "logs"]);
    expect(MENU_SECTIONS).toEqual([...menuSections(false), "developer"]);
    expect(menuSections(true)).toEqual(MENU_SECTIONS);
    // a section asked for: the menu expanded there, the asking counted (the menu's focus), the panel kept
    h.store.getState().setMenu(true, "logs");
    expect(h.store.getState().menu).toEqual({
      panelOpen: true,
      sheetOpen: false,
      toPhone: false,
      at: "panel",
      section: "logs",
      asked: 1,
      group: null,
    });
    expect(h.deps.stored.get("ngfxe.menu")).toBe("expanded");
    // collapsed: the section stays, nothing is asked
    h.store.getState().setMenu(false);
    expect(h.store.getState().menu).toEqual({
      panelOpen: false,
      sheetOpen: false,
      toPhone: false,
      at: "panel",
      section: "logs",
      asked: 1,
      group: null,
    });
    expect(h.deps.stored.get("ngfxe.menu")).toBe("collapsed");
    // expanded again with no section named: where it was, and no asking
    h.store.getState().setMenu(true);
    expect(h.store.getState().menu).toEqual({
      panelOpen: true,
      sheetOpen: false,
      toPhone: false,
      at: "panel",
      section: "logs",
      asked: 1,
      group: null,
    });
    // the panel is kept, the section never: a page loaded again is at Actions
    expect([...h.deps.stored.keys()].filter((k) => k.startsWith("ngfxe.menu"))).toEqual(["ngfxe.menu"]);
    const again = createAppStore(h.core, h.deps);
    expect(again.getState().menu).toMatchObject({ panelOpen: true, section: "actions", sheetOpen: false });
  });

  it("starts every phone with the menu at Actions, and a restart with it where it was", async () => {
    const h = await started();
    await h.store.getState().powerOn();
    h.store.getState().setMenu(true, "files");
    h.store.getState().setMenu(true, "status", MEDIA_GROUP);
    await h.store.getState().restart("kept");
    expect(h.store.getState().menu).toMatchObject({ section: "status", group: MEDIA_GROUP });
    h.store.getState().stop(true);
    await vi.waitFor(() => {
      expect(h.store.getState().phone).toBeNull();
    });
    // the panel hidden stays hidden: only the section starts over
    h.store.getState().setPanel(false);
    await h.store.getState().powerOn();
    expect(h.store.getState().menu).toMatchObject({ panelOpen: false, section: "actions", group: null });
  });

  it("starts a phone without the menu's sheet over it, however the last one's page ended", async () => {
    const h = await started();
    h.store.getState().setMenuAt("sheet");
    h.store.getState().setMenu(true, "status");
    // a restart leaves it as it is
    await h.store.getState().restart("kept");
    expect(h.store.getState().menu).toMatchObject({ sheetOpen: true, section: "status" });
    h.store.getState().stop(true);
    await vi.waitFor(() => {
      expect(h.store.getState().phone).toBeNull();
    });
    await h.store.getState().powerOn();
    expect(h.store.getState().menu).toMatchObject({ at: "sheet", sheetOpen: false, section: "actions" });
  });

  it("keeps the panel and the sheet apart: the sheet opened where the menu is one, never kept, never the panel's", async () => {
    const h = await started();
    h.store.getState().setPanel(false);
    // the shell says the menu is a sheet: a command shows it there, the panel's choice untouched
    h.store.getState().setMenuAt("sheet");
    h.store.getState().setMenu(true, "keyboard");
    expect(h.store.getState().menu).toEqual({
      panelOpen: false,
      sheetOpen: true,
      toPhone: false,
      at: "sheet",
      section: "keyboard",
      asked: 1,
      group: null,
    });
    expect(h.deps.stored.get("ngfxe.menu")).toBe("collapsed");
    expect(menuShown(h.store.getState().menu)).toBe(true);
    h.store.getState().setSheet(false);
    expect(h.store.getState().menu.sheetOpen).toBe(false);
    expect(h.deps.stored.get("ngfxe.menu")).toBe("collapsed");
    // moved while open (the window widened): the sheet closes, the panel as the person left it
    h.store.getState().setSheet(true);
    h.store.getState().setMenuAt("panel");
    expect(h.store.getState().menu).toMatchObject({ at: "panel", panelOpen: false, sheetOpen: false });
    expect(menuShown(h.store.getState().menu)).toBe(false);
    // the panel's own: kept
    h.store.getState().setPanel(true);
    expect(createAppStore(h.core, h.deps).getState().menu).toMatchObject({ panelOpen: true, sheetOpen: false });
  });

  it("closes a section by its own header: none open, and an asking opens one again", async () => {
    const h = await started();
    expect(h.store.getState().menu.section).toBe("actions");
    // another's header: that one is the open one
    h.store.getState().toggleSection("status");
    expect(h.store.getState().menu).toEqual({
      panelOpen: true,
      sheetOpen: false,
      toPhone: false,
      at: "panel",
      section: "status",
      asked: 0,
      group: null,
    });
    // its own header: none is open, the menu still expanded
    h.store.getState().toggleSection("status");
    expect(h.store.getState().menu).toEqual({
      panelOpen: true,
      sheetOpen: false,
      toPhone: false,
      at: "panel",
      section: null,
      asked: 0,
      group: null,
    });
    // collapsed and expanded again with nothing named: none still
    h.store.getState().setMenu(false);
    h.store.getState().setMenu(true);
    expect(h.store.getState().menu.section).toBeNull();
    // a section asked for from elsewhere opens it
    h.store.getState().setMenu(true, "logs");
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "logs", asked: 1 });
    // asked for at a group: that section, the group named; another asking without one, the section's top
    h.store.getState().setMenu(true, "status", MEDIA_GROUP);
    expect(h.store.getState().menu).toMatchObject({ section: "status", group: MEDIA_GROUP, asked: 2 });
    h.store.getState().setMenu(true, "status");
    expect(h.store.getState().menu).toMatchObject({ section: "status", group: null, asked: 3 });
    h.store.getState().setMenu(true, "status", MEDIA_GROUP);
    h.store.getState().toggleSection("logs");
    expect(h.store.getState().menu).toMatchObject({ section: "logs", group: null });
  });

  it("has the developer's section only while the developer options are shown", async () => {
    const h = await started();
    // hidden: not opened, whoever asks — the menu as it was, nothing kept
    h.store.getState().toggleSection("developer");
    expect(h.store.getState().menu).toEqual({
      panelOpen: true,
      sheetOpen: false,
      toPhone: false,
      at: "panel",
      section: "actions",
      asked: 0,
      group: null,
    });
    h.store.getState().setMenu(true, "developer");
    expect(h.store.getState().menu).toEqual({
      panelOpen: true,
      sheetOpen: false,
      toPhone: false,
      at: "panel",
      section: "actions",
      asked: 0,
      group: null,
    });
    // shown: the menu is not taken there; it opens as any section does
    h.store.getState().setDeveloper(true);
    expect(h.store.getState().menu.section).toBe("actions");
    h.store.getState().toggleSection("developer");
    expect(h.store.getState().menu.section).toBe("developer");
    // hidden while it is the open one: it closes, and none is open
    h.store.getState().setDeveloper(false);
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: null });
    // hidden while another is open: that one stays
    h.store.getState().setDeveloper(true);
    h.store.getState().setMenu(true, "logs");
    h.store.getState().setDeveloper(false);
    expect(h.store.getState().menu.section).toBe("logs");
  });

  it("ignores a kept status panel: the panel is gone", async () => {
    const h = await started();
    h.deps.stored.set("ngfxe.panel", "collapsed");
    const again = createAppStore(h.core, h.deps);
    expect("panel" in again.getState()).toBe(false);
    expect(again.getState().menu.section).toBe("actions");
  });

  it("reads a profile's kept menu, and before it the former inspector's: a closed one is the rail", () => {
    // the menu's own word wins; without it the inspector's; without either, expanded
    expect(menuOpenOf("expanded", "closed")).toBe(true);
    expect(menuOpenOf("collapsed", "open")).toBe(false);
    expect(menuOpenOf(null, "closed")).toBe(false);
    expect(menuOpenOf(null, "open")).toBe(true);
    expect(menuOpenOf(null, null)).toBe(true);
    expect(menuOpenOf("", null)).toBe(true);
  });

  it("opens the Keyboard section for the window's key map command", async () => {
    const h = await started();
    await h.store.getState().powerOn();
    h.store.getState().setMenu(false);
    h.store.getState().runCommand("keymap");
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "keyboard" });
    expect(h.store.getState().dialog).toBeNull();
  });

  it("reads a kept stage: the three settings, everything else no choice — the retired stages, the unknown", () => {
    expect(STAGES).toEqual(["minimal", "dynamic", "lights"]);
    expect(keptStage("minimal")).toBe("minimal");
    expect(keptStage("dynamic")).toBe("dynamic");
    expect(keptStage("lights")).toBe("lights");
    for (const v of ["studio", "aurora", "", "neon", "Minimal", null]) expect(keptStage(v)).toBe(null);
    // the whole app's stage, as a page starts with no phone: a kept choice, else Minimal
    expect(stageOf(null)).toBe("minimal");
    expect(stageOf("minimal")).toBe("minimal");
    expect(stageOf("dynamic")).toBe("dynamic");
    for (const [kept, stage] of [
      ["studio", "minimal"],
      ["aurora", "minimal"],
      ["neon", "minimal"],
      ["minimal", "minimal"],
      ["dynamic", "dynamic"],
    ] as const) {
      const deps = fakeDeps();
      deps.stored.set("ngfxe.stage", kept);
      expect(createAppStore(createMockCore(), deps).getState().stage).toBe(stage);
    }
  });
});

describe("the running phone's reports", () => {
  /** A phone running, held still, and the reports of the test. */
  async function told() {
    const { core, emit } = handCore({ still: true });
    const h = await runningStore(undefined, { core });
    const says = (now: Partial<PhoneStatus>) => {
      emit("status", reportOf(h, now));
    };
    const phone = () => {
      const p = h.store.getState().phone;
      if (p === null) throw new Error("no phone runs");
      return p;
    };
    return { h, says, phone };
  }

  it("leave it the object it was where nothing but what moves with each of them moved", async () => {
    const { h, says, phone } = await told();
    // long after its start, which the page follows for a while
    says({ guest_ms: 59_000 });
    const was = phone();
    says({ guest_ms: 60_000, steps: 1_560_000_000, speed_pct: 63, second_core_ms: 40_000, mic_level: 900 });
    expect(phone()).toBe(was);
    expect(h.store.getState().pulse).toMatchObject({
      guest_ms: 60_000,
      steps: 1_560_000_000,
      speed_pct: 63,
      second_core_ms: 40_000,
      mic_level: 900,
    });
    // what is drawn from the phone can't read them there
    for (const moving of Object.keys(h.store.getState().pulse)) expect(phone().status).not.toHaveProperty(moving);
    says({ guest_ms: 60_250, display_light: 40 });
    expect(phone()).not.toBe(was);
    expect(phone().status.display_light).toBe(40);
  });

  it("count the snapshots it went back to by its clock, anew with each start", async () => {
    const { h, says, phone } = await told();
    expect(phone().restores).toBe(0);
    says({ guest_ms: 60_000 });
    says({ guest_ms: 60_000, paused: true });
    expect(phone().restores).toBe(0);
    says({ guest_ms: 41_000 });
    says({ guest_ms: 41_250 });
    expect(phone().restores).toBe(1);
    says({ guest_ms: 9_000 });
    expect(phone().restores).toBe(2);
    const { session } = phone();
    await h.store.getState().restart("kept");
    expect(phone().session).toBe(session + 1);
    expect(phone().restores).toBe(0);
  });
});

describe("the session's log under a burst", () => {
  /** The demo core with its events in the test's hand too (a late line after a close among them), and the frame the
   *  store asks for held until given. */
  async function held() {
    const { core, emit } = handCore();
    const print = (lines: string[]) => {
      emit("log", lines);
    };
    // the worker's messages come after the close: a line of the session closed may come after it
    const closePhone = () => {
      core.closePhone();
      print(["a late line of the session closed"]);
    };
    const frames: (() => void)[] = [];
    const deps = { ...fakeDeps(), frame: (f: () => void) => void frames.push(f) };
    const store = createAppStore({ ...core, closePhone }, deps);
    await store.getState().start();
    await store.getState().powerOn();
    for (let i = 0; i < 200 && store.getState().phone?.state !== "running"; i++) await wait(10);
    for (const f of frames.splice(0)) f();
    return { store, frames, print, emit };
  }

  it("is taken into the store once a frame, however many events come, and kept bounded", async () => {
    const { store, frames, print } = await held();
    const before = store.getState().phoneLog;
    let changes = 0;
    const off = store.subscribe((s, old) => {
      if (s.phoneLog !== old.phoneLog) changes++;
    });
    // a machine flat out: 5,000 events of a line each between two frames, a host link's line among them
    for (let i = 1; i <= 5000; i++)
      print([i === 4000 ? "FBUS client 127.0.0.1:5555 connected at step 7" : `line ${i}`]);
    expect(changes).toBe(0);
    expect(frames).toHaveLength(1);
    frames.splice(0)[0]?.();
    off();
    expect(changes).toBe(1);
    const log = store.getState().phoneLog;
    expect(log).toHaveLength(LOG_TAIL);
    expect(log.at(-1)).toBe("line 5000");
    expect(log[0]).toBe(`line ${5001 - LOG_TAIL}`);
    expect(before.length).toBeGreaterThan(0);
    // the links' own line kept apart though the log's tail moved past it
    expect(store.getState().phoneLinks).toEqual(["FBUS client 127.0.0.1:5555 connected at step 7"]);
  });

  it("is taken at once when the phone's state changes: a failure's view shows the lines before it", async () => {
    const { store, frames, print, emit } = await held();
    print(["the last line before the failure"]);
    expect(store.getState().phoneLog.at(-1)).not.toBe("the last line before the failure");
    emit("state", { panicked: "demo: stopped" });
    expect(store.getState().phone?.state).toEqual({ panicked: "demo: stopped" });
    expect(store.getState().phoneLog.at(-1)).toBe("the last line before the failure");
    for (const f of frames.splice(0)) f();
    expect(store.getState().phoneLog.filter((l) => l === "the last line before the failure")).toHaveLength(1);
  });

  it("of a session restarted is forgotten: the new session's log is its own", async () => {
    const { store, frames } = await held();
    await store.getState().restart("kept");
    for (const f of frames.splice(0)) f();
    expect(store.getState().phoneLog).toEqual([
      "demo: the machine is a test pattern; the keys are echoed on the screen",
    ]);
  });
});

describe("tailOf", () => {
  it("is the last n of the two, made once", () => {
    expect(tailOf(["a", "b", "c"], ["d"], 3)).toEqual(["b", "c", "d"]);
    expect(tailOf(["a"], ["b", "c", "d", "e"], 3)).toEqual(["c", "d", "e"]);
    expect(tailOf([], [], 3)).toEqual([]);
    expect(tailOf(["a", "b"], ["c"], 5)).toEqual(["a", "b", "c"]);
  });
});

describe("the host links' lines", () => {
  it("are the session's own lines of a client coming and going, not the frames the links carry", () => {
    expect(isLinkLine("FBUS client 127.0.0.1:53692 connected at step 10608000")).toBe(true);
    expect(isLinkLine("IR   client gone at step 84630000")).toBe(true);
    expect(isLinkLine("FBUS << 1e 00 0c d1")).toBe(false);
    expect(isLinkLine("IR   >> c0 ff")).toBe(false);
    expect(isLinkLine("fbus-tcp  listening on 127.0.0.1:5555 (the phone's FBUS cable)")).toBe(false);
  });
});

describe("power on", () => {
  it("refuses wrong options before the core is asked, in the core's words", async () => {
    const { store, core } = await started();
    const open = vi.spyOn(core, "open");
    store.getState().setDraft({ sim: "pin", pin: "12" });
    await store.getState().powerOn();
    expect(open).not.toHaveBeenCalled();
    expect(store.getState().phone).toBeNull();
    expect(store.getState().message).toEqual({ text: "The SIM PIN is 4 to 8 digits.", error: true });
  });

  it("says what the browser lacks to show a phone, and starts nothing nor asks for sound", async () => {
    const core = createMockCore({ tickMs: 20 });
    const words = "This browser cannot run a phone: it has no OffscreenCanvas.";
    core.phoneLacks = () => words;
    const h = await started({ tickMs: 20 }, core);
    const open = vi.spyOn(core, "open");
    const attach = vi.spyOn(core, "attachDisplay");
    await h.store.getState().powerOn();
    expect(open).not.toHaveBeenCalled();
    expect(attach).not.toHaveBeenCalled();
    expect(h.deps.audioAsked).toBe(0);
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().message).toEqual({ text: words, error: true });
    // a browser that has it: the phone runs
    core.phoneLacks = () => null;
    await h.store.getState().powerOn();
    await running(h);
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("refuses an image that cannot run", async () => {
    const { store } = await started({ unrunnable: true });
    await store.getState().powerOn("dies/zz99-0100/r1/final.nor");
    expect(store.getState().phone).toBeNull();
    expect(store.getState().message?.error).toBe(true);
  });

  it("runs the phone: its face, folder, status, scale; the audio asked for in the click", async () => {
    const h = await started();
    const { store, deps } = h;
    store.getState().setDraft({ scale: 4 });
    const p = store.getState().powerOn();
    expect(deps.audioAsked).toBe(1);
    expect(store.getState().phone).toMatchObject({
      state: "opening",
      scale: 4,
      size: { n: 4, above: false },
      measure: null,
      photo: false,
    });
    await p;
    await running(h);
    const ph = store.getState().phone;
    expect(ph?.folder).toBe("this browser's phones/ab12-0100 (demo)");
    expect(ph?.face.names).toContain("power");
    await wait(60);
    expect(store.getState().pulse.steps).toBeGreaterThan(0);
    expect(store.getState().phoneLog[0]).toMatch(/test pattern/);
  });

  it("hands on whether phones start fast, chosen or not, at a start and a restart", async () => {
    const core = createMockCore({ tickMs: 20 });
    const open = vi.spyOn(core, "open");
    const store = createAppStore(core, fakeDeps());
    await store.getState().start();
    for (let i = 0; i < 200 && store.getState().library === null; i++) await wait(10);
    const fast = () => open.mock.calls.at(-1)?.[3];
    // nobody chose: the core goes by the phone
    await store.getState().startPhone("phone:everyday");
    expect(fast()).toBeUndefined();
    // the phone that runs is left as it is
    store.getState().setFastStart(true);
    expect(open).toHaveBeenCalledTimes(1);
    await store.getState().restart("kept");
    expect(open).toHaveBeenCalledTimes(2);
    expect(fast()).toBe(true);
    store.getState().setFastStart(false);
    await store.getState().restart("kept");
    expect(fast()).toBe(false);
  });

  it("stops the phone: Home back, its files said written once the core lists the library again", async () => {
    const h = await started();
    await h.store.getState().powerOn();
    await running(h);
    const lost = vi.spyOn(h.core, "focusLost");
    h.store.getState().closePhone();
    expect(lost).toHaveBeenCalled();
    expect(h.store.getState().phone).toBeNull();
    // a snapshot or a screenshot just taken may still be being written: said until the core lists the library again
    expect(h.store.getState().closing).toBe(true);
    expect(h.store.getState().message?.text).toBe("Closing the phone…");
    for (let i = 0; i < 200 && h.store.getState().closing; i++) await wait(10);
    expect(h.store.getState().closing).toBe(false);
    expect(h.store.getState().message?.text).toBe("Stopped: the phone is saved");
  });

  it("says a stopped phone's files are written only once the core has listed the library again", async () => {
    const core = createMockCore({ tickMs: 20 });
    // the core's library held back after the close — its keeper still writing — then given
    let closed = false;
    const held: (() => void)[] = [];
    const on = ((event: string, cb: (payload: unknown) => void) =>
      core.on(event as "library", (payload) => {
        if (event === "library" && closed) held.push(() => cb(payload));
        else cb(payload);
      })) as Core["on"];
    const closePhone = () => {
      closed = true;
      core.closePhone();
    };
    const store = createAppStore({ ...core, on, closePhone }, fakeDeps());
    await store.getState().start();
    await store.getState().powerOn();
    for (let i = 0; i < 200 && store.getState().phone?.state !== "running"; i++) await wait(10);
    store.getState().closePhone();
    await wait(300);
    expect(store.getState().closing).toBe(true);
    expect(store.getState().message?.text).toBe("Closing the phone…");
    for (const give of held.splice(0)) give();
    expect(store.getState().closing).toBe(false);
    expect(store.getState().message?.text).toMatch(/^Stopped: the phone (is saved|keeps no memory)$/);
  });

  it("shows a refusal of the core as the failure view's", async () => {
    const core: Core = createMockCore();
    vi.spyOn(core, "open").mockRejectedValue(new Error("That flash image is no longer in this browser's storage"));
    const store = createAppStore(core, fakeDeps());
    await store.getState().start();
    await store.getState().powerOn();
    expect(store.getState().phone?.state).toEqual({
      refused: ["That flash image is no longer in this browser's storage"],
    });
  });

  it("starts a failed phone again from its kept state, its rewind capture or its snapshot", async () => {
    const h = await started();
    await h.store.getState().powerOn("images/crash.nor");
    await wait(1400);
    const ph = h.store.getState().phone;
    expect(ph?.state).toEqual({ panicked: "demo: the machine stopped on purpose (crash.nor (fails on purpose))" });
    expect(ph?.rewind?.path).toMatch(/rewind-(lle-)?\d{8}-\d{6}\.snap$/);
    const open = vi.spyOn(h.core, "open");
    const session = ph?.session ?? 0;
    await h.store.getState().restart({ snapshot: ph?.rewind?.path ?? "" });
    expect(open).toHaveBeenCalledWith(
      "images/crash.nor",
      expect.any(Object),
      { snapshot: ph?.rewind?.path },
      undefined,
      undefined,
    );
    expect(h.store.getState().phone?.session).toBe(session + 1);
    expect(h.store.getState().phoneLog).toEqual([
      "demo: the machine is a test pattern; the keys are echoed on the screen",
    ]);
  });
});

describe("where Stop leads: Home, whichever page the phone was started from", () => {
  type Page = "home" | "model";
  const PAGES: Page[] = ["home", "model"];
  const named = (page: Page) => (page === "home" ? "Home" : "a model's page");

  /** The demo's phone `key` started from `page` — Home, or its model's page —, running and switched on. */
  async function from(page: Page, key = "phone:everyday", opts: MockOptions = { tickMs: 20 }) {
    const h = await started(opts, createMockCore(opts));
    const product = cardOf(h.store.getState(), key)?.product ?? "";
    expect(product).not.toBe("");
    if (page === "model") {
      h.store.getState().openModel(product);
    }
    expect(h.store.getState().route).toBe(page);
    await h.store.getState().startPhone(key);
    await running(h);
    for (let i = 0; i < 400 && h.store.getState().phone?.status.powered !== true; i++) await wait(10);
    expect(h.store.getState().phone?.status.powered).toBe(true);
    return { ...h, product };
  }

  /** The phone stopped and Home shown — a model's page it was started from kept as it was, a click away —, the stopped
   *  line said there once its files are written. */
  async function atHome(h: Harness & { product: string }, page: Page, said: RegExp) {
    const s = h.store.getState();
    expect(s.phone).toBeNull();
    expect(s.route).toBe("home");
    expect(s.ask).toBeNull();
    if (page === "model") expect(s.flow.product).toBe(h.product);
    for (let i = 0; i < 300 && h.store.getState().closing; i++) await wait(10);
    expect(h.store.getState().message?.text).toMatch(said);
  }

  it("says a snapshot Stop could not save in Stop's dialog alone: no notice for a toast or the status line", async () => {
    const h = await from("home", "phone:everyday", { tickMs: 20, fail: "snapshot" });
    const notices: (string | undefined)[] = [];
    const off = h.store.subscribe((s, before) => {
      if (s.notice !== before.notice) notices.push(s.notice?.text);
    });
    await h.store.getState().snapshotAndStop();
    off();
    const s = h.store.getState();
    expect(s.stopProblem).toMatch(/^Snapshot not saved\. /);
    expect(s.ask).toEqual({ kind: "stop", key: "phone:everyday" });
    expect(s.stopSaving).toBe(false);
    expect(notices).toEqual([]);
    expect(s.phone?.state).toBe("running");
  });

  for (const page of PAGES) {
    it(`Stop now, from ${named(page)}: Home`, async () => {
      const h = await from(page);
      h.store.getState().stop(true);
      await atHome(h, page, /^Stopped: Everyday phone is saved$/);
    });

    it(`Switch off and stop, from ${named(page)}: Home once its firmware has shut down`, async () => {
      const h = await from(page);
      const done = h.store.getState().switchOffAndStop();
      // switching off: the phone and its page stay meanwhile
      expect(h.store.getState().switchingOff).toBe(true);
      expect(h.store.getState().route).toBe(page);
      await done;
      await atHome(h, page, /^Stopped: Everyday phone is saved$/);
    });

    it(`Save snapshot and stop, from ${named(page)}: Home once the snapshot is listed`, async () => {
      const h = await from(page);
      await h.store.getState().snapshotAndStop();
      await atHome(h, page, /^Stopped: Everyday phone is saved/);
      const kept = h.store.getState().snapshotsOf["phone:everyday"] ?? [];
      expect(kept.some((x) => x.name.startsWith("Before it stopped"))).toBe(true);
    });

    it(`Stop and delete this phone instance, from ${named(page)}: Home, and said there once it is deleted`, async () => {
      const h = await from(page);
      const done = h.store.getState().stopAndDelete();
      // stopped at once, Home at once: its card there says it is being deleted
      expect(h.store.getState().phone).toBeNull();
      expect(h.store.getState().route).toBe("home");
      expect(h.store.getState().removing).toBe("phone:everyday");
      await done;
      const s = h.store.getState();
      expect(s.route).toBe("home");
      expect(s.removing).toBeNull();
      expect(s.library?.phones.some((x) => x.key === "phone:everyday")).toBe(false);
      expect(s.message).toEqual({
        text: "Everyday phone is deleted. Its flash image stays.",
        error: false,
      });
    });

    it(`a deletion refused, from ${named(page)}: Home, the phone still listed and the core's words said`, async () => {
      const h = await from(page, "phone:everyday", { tickMs: 20, fail: "delete" });
      await h.store.getState().stopAndDelete();
      const s = h.store.getState();
      expect(s.route).toBe("home");
      expect(s.phone).toBeNull();
      expect(s.library?.phones.some((x) => x.key === "phone:everyday")).toBe(true);
      expect(s.message).toEqual({
        text: "Everyday phone was not deleted: its folder is in use by another program",
        error: true,
      });
    });

    it(`the Phone menu, the palette and the close shortcut ask, then Home, from ${named(page)}`, async () => {
      const h = await from(page);
      // *Phone › Stop (back to Home)*, the palette's *Stop the phone…* and the key map's close: one command
      h.store.getState().runCommand("close");
      expect(h.store.getState().ask).toEqual({ kind: "stop", key: "phone:everyday" });
      expect(h.store.getState().route).toBe(page);
      h.store.getState().stop(true);
      await atHome(h, page, /^Stopped: Everyday phone/);
    });

    it(`the desktop window's close asks, then Home, from ${named(page)}`, async () => {
      const h = await from(page);
      h.store.getState().askClose();
      expect(h.store.getState().ask).toEqual({ kind: "stop", key: "phone:everyday" });
      h.store.getState().stop(true);
      await atHome(h, page, /^Stopped: Everyday phone/);
      expect(h.store.getState().closeAsked).toBe(true);
    });
  }

  it("a phone started from a new phone's dialog (a firmware image's Start): Home, its model's page kept as it was", async () => {
    const h = await started();
    h.store.getState().configureNew("dies/ab12-0100/r3/final.nor");
    expect(h.store.getState().flow.configuring).toBe(true);
    h.store.getState().setFlow({ name: "Travel phone" });
    await h.store.getState().createPhone(true);
    await running(h);
    expect(h.store.getState().route).toBe("model");
    h.store.getState().stop(true);
    await atHome({ ...h, product: "AB-12" }, "model", /^Stopped: Travel phone is saved/);
  });

  it("a phone stopped by a failure: at once, unasked, and Home — from Home and from a model's page", async () => {
    for (const page of PAGES) {
      const h = await started();
      if (page === "model") h.store.getState().openModel("AB-12");
      await h.store.getState().powerOn("images/crash.nor");
      for (let i = 0; i < 300 && typeof h.store.getState().phone?.state !== "object"; i++) await wait(10);
      const failed = h.store.getState().phone?.state;
      expect(typeof failed === "object" && "panicked" in failed).toBe(true);
      expect(h.store.getState().route).toBe(page);
      // its failure view's *Back to all phones*, or the top bar's Stop: no question
      h.store.getState().stop();
      expect(h.store.getState().ask).toBeNull();
      expect(h.store.getState().phone).toBeNull();
      expect(h.store.getState().route).toBe("home");
    }
  });

  // the core holds no phone after a refusal: a close of it lists no library, and the next start waited a minute for one
  const REFUSALS = [
    ["an old snapshot", "refusing snapshot: the snapshot was taken on a different die", { snapshot: "old.snap" }],
    ["a memory that cannot be read", "cannot read phones/everyday/final.nor", undefined],
  ] as const;
  for (const [what, words, from] of REFUSALS) {
    it(`a start refused for ${what}: Back to all phones closes nothing, and the next start runs at once`, async () => {
      const h = await started({ tickMs: 20 });
      vi.spyOn(h.core, "open").mockRejectedValueOnce(new Error(words));
      const close = vi.spyOn(h.core, "closePhone");
      await h.store.getState().startPhone("phone:everyday", from);
      expect(h.store.getState().phone?.state).toEqual({ refused: [words] });
      h.store.getState().stop(true);
      expect(h.store.getState()).toMatchObject({ phone: null, route: "home", closing: false, message: null });
      expect(close).not.toHaveBeenCalled();
      await h.store.getState().startPhone("phone:everyday");
      await running(h);
    });
  }

  it("an older version's snapshot: a new phone from its memory starts, the phone it is of as it was", async () => {
    const h = await started({ tickMs: 20, fail: "older" });
    const { list } = await h.core.snapshots("phone:everyday");
    const file = list[0]?.file ?? "";
    await h.store.getState().startPhone("phone:everyday", { snapshot: file });
    const state = h.store.getState().phone?.state;
    expect(state).toMatchObject({ old_snapshot: { key: "phone:everyday", file, later: false } });
    // a copy the core refuses: said, the failure view as it was
    vi.spyOn(h.core, "copyPhone").mockRejectedValueOnce(new Error("The browser's storage is full"));
    await h.store.getState().phoneFromSnapshot();
    expect(h.store.getState().message).toMatchObject({ text: "The browser's storage is full", error: true });
    expect(h.store.getState().phone?.state).toEqual(state);
    await h.store.getState().phoneFromSnapshot();
    await running(h);
    const s = h.store.getState();
    const made = s.library?.phones.find((p) => p.key === s.phone?.key);
    expect(made).toMatchObject({ name: "Copy of Everyday phone", snapshots: 0 });
    expect(s.message).toEqual({ text: "Created Copy of Everyday phone", error: false });
    expect(s.library?.phones.find((p) => p.key === "phone:everyday")).toMatchObject({ snapshots: list.length });
    // no snapshot was refused here: nothing is made
    await h.store.getState().phoneFromSnapshot();
    expect(h.store.getState().library?.phones).toHaveLength(s.library?.phones.length ?? 0);
  });

  it("an older version's snapshot loaded into the running phone: a new phone is made, and the running one runs on", async () => {
    const h = await started({ tickMs: 20, fail: "older" });
    const { list } = await h.core.snapshots("phone:everyday");
    await h.store.getState().startPhone("phone:everyday");
    await running(h);
    const load = async () => {
      h.store.getState().runCommand("load-last");
      await vi.waitFor(() => {
        expect(h.store.getState().oldSnapshot).not.toBeNull();
      });
    };
    await load();
    // its dialog says it, and no toast beside it
    expect(h.store.getState().oldSnapshot).toMatchObject({ key: "phone:everyday", later: false });
    expect(h.store.getState().notice?.text ?? "").not.toMatch(/snapshot/);
    h.store.getState().closeOldSnapshot();
    expect(h.store.getState().oldSnapshot).toBeNull();
    await load();
    // a copy the core refuses: said, the dialog as it was
    vi.spyOn(h.core, "copyPhone").mockRejectedValueOnce(new Error("The browser's storage is full"));
    await h.store.getState().phoneFromSnapshot();
    expect(h.store.getState().notice).toMatchObject({ text: "The browser's storage is full", error: true });
    expect(h.store.getState().oldSnapshot).not.toBeNull();
    const before = h.store.getState().library?.phones.length ?? 0;
    await h.store.getState().phoneFromSnapshot();
    const s = h.store.getState();
    expect(s.oldSnapshot).toBeNull();
    expect(s.notice).toMatchObject({ text: "Created Copy of Everyday phone: it's in All phones", error: false });
    expect(s.phone).toMatchObject({ key: "phone:everyday", state: "running" });
    expect(s.library?.phones).toHaveLength(before + 1);
    expect(s.library?.phones.find((p) => p.key === "phone:everyday")).toMatchObject({ snapshots: list.length });
    // stopped with the dialog open: gone with the phone
    await load();
    s.stop(true);
    expect(h.store.getState().oldSnapshot).toBeNull();
  });

  it("an earlier run's snapshot loaded into the running phone: asked, and the phone starts again from it only then", async () => {
    const h = await started({ tickMs: 20, fail: "earlier" });
    await h.store.getState().startPhone("phone:everyday");
    await running(h);
    const { list } = await h.core.snapshots("phone:everyday");
    const newest = list.find((s) => !s.rewind);
    const open = vi.spyOn(h.core, "open");
    const close = vi.spyOn(h.core, "closePhone");
    const load = async () => {
      h.store.getState().runCommand("load-last");
      await vi.waitFor(() => {
        expect(h.store.getState().earlierRun).not.toBeNull();
      });
    };
    await load();
    // its question says it, and no toast beside it; the phone runs on
    expect(h.store.getState().earlierRun).toMatchObject({ key: "phone:everyday", file: newest?.file });
    expect(h.store.getState().notice?.text ?? "").not.toMatch(/snapshot/i);
    h.store.getState().closeEarlierRun();
    expect(h.store.getState().earlierRun).toBeNull();
    // asked again, over the question that still stands: nothing is restored by the command itself
    await load();
    h.store.getState().runCommand("load-last");
    await vi.waitFor(() => {
      expect(h.store.getState().earlierRun).not.toBeNull();
    });
    expect(open).not.toHaveBeenCalled();
    expect(close).not.toHaveBeenCalled();
    h.store.getState().restoreSnapshot(h.store.getState().earlierRun?.file ?? "");
    expect(h.store.getState().earlierRun).toBeNull();
    await vi.waitFor(() => {
      expect(open).toHaveBeenCalledWith(
        "phone:everyday",
        expect.anything(),
        { snapshot: newest?.file },
        undefined,
        undefined,
      );
    });
    await running(h);
    // stopped with the question open: gone with the phone
    await load();
    h.store.getState().stop(true);
    expect(h.store.getState().earlierRun).toBeNull();
  });

  it("a phone stopped while it opens, then refused: nothing is waited for", async () => {
    const h = await started({ tickMs: 20 });
    let refuse: (e: Error) => void = () => undefined;
    vi.spyOn(h.core, "open").mockImplementationOnce(() => new Promise((_, no) => (refuse = no)));
    const start = h.store.getState().startPhone("phone:everyday");
    await vi.waitFor(() => {
      expect(h.store.getState().phone?.state).toBe("opening");
    });
    h.store.getState().stop(true);
    expect(h.store.getState().closing).toBe(true);
    refuse(new Error("cannot read phones/everyday/final.nor"));
    await start;
    expect(h.store.getState().closing).toBe(false);
    await h.store.getState().startPhone("phone:everyday");
    await running(h);
  });
});

describe("Home's Delete of a phone instance", () => {
  it("says it is deleted once the core lists the library without it", async () => {
    const h = await started();
    await h.store.getState().deletePhone("phone:everyday");
    const s = h.store.getState();
    expect(s.library?.phones.some((x) => x.key === "phone:everyday")).toBe(false);
    expect(s.message).toEqual({ text: "Everyday phone is deleted", error: false });
  });

  it("says only why, in the instance's name, where the core could not delete it", async () => {
    const h = await started({ tickMs: 20, fail: "delete" });
    const said: string[] = [];
    h.store.subscribe((s, was) => {
      if (s.message !== was.message && s.message) said.push(s.message.text);
    });
    await h.store.getState().deletePhone("phone:everyday");
    const s = h.store.getState();
    expect(s.library?.phones.some((x) => x.key === "phone:everyday")).toBe(true);
    expect(s.message).toEqual({
      text: "Everyday phone was not deleted: its folder is in use by another program",
      error: true,
    });
    // said once, and never that it is deleted
    expect(said.filter((t) => t.includes("deleted"))).toEqual([
      "Everyday phone was not deleted: its folder is in use by another program",
    ]);
  });
});

describe("a phone's reset the core refused", () => {
  it("says only why, in the instance's name: its memory stays", async () => {
    const h = await started({ tickMs: 20, fail: "reset" });
    const said: string[] = [];
    h.store.subscribe((s, was) => {
      if (s.message !== was.message && s.message) said.push(s.message.text);
    });
    expect(await h.store.getState().reset("phone:everyday")).toBe(false);
    const why = "Everyday phone was not reset: it is open in another tab. Close it there, then try again.";
    expect(h.store.getState().message).toEqual({ text: why, error: true });
    expect(said).toEqual([why]);
  });
});

describe("the window's commands", () => {
  const phone = () => runningStore();

  it("pause, full speed, hold the power key", async () => {
    const h = await phone();
    const cmd = vi.spyOn(h.core, "command");
    h.store.getState().runCommand("pause");
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "pause" });
    expect(h.store.getState().phone?.status.paused).toBe(true);
    h.store.getState().runCommand("pause");
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "resume" });
    h.store.getState().runCommand("speed");
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "full_speed", on: true });
    h.store.getState().runCommand("power");
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "power" });
    // a phone that is on: switching off, its state says so until it is off (`./power.test.ts`)
    expect(h.store.getState().phone?.poweringOff).toBeTypeOf("number");
  });

  it("the dialogs, the snapshots, the screenshot at the screen's scale, the zoom", async () => {
    const h = await phone();
    const cmd = vi.spyOn(h.core, "command");
    h.store.getState().runCommand("sms");
    expect(h.store.getState().dialog).toBe("sms");
    h.store.getState().runCommand("call");
    expect(h.store.getState().dialog).toBe("call");
    // the key map is no dialog: the menu's Keyboard section
    h.store.getState().runCommand("keymap");
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "keyboard" });
    h.store.getState().runCommand("load");
    expect(h.deps.picked).toEqual(["snapshot"]);
    h.store.getState().runCommand("load-last");
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "load_snapshot" });
    h.store.getState().placeScale({ fit: 8, real: null, tall: true }, true);
    h.store.getState().setScale(3);
    h.store.getState().runCommand("screenshot");
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "screenshot", scale: 3 });
    h.store.getState().runCommand("zoom-in");
    expect(h.store.getState().phone).toMatchObject({ scale: 4, size: { n: 4, above: false } });
    h.store.getState().setScale(1);
    h.store.getState().runCommand("zoom-out");
    expect(h.store.getState().phone?.scale).toBe(1);
    h.store.getState().setScale(9);
    expect(h.store.getState().phone?.scale).toBe(8);
    h.store.getState().runCommand("zoom-in");
    expect(h.store.getState().phone?.scale).toBe(8);
    h.store.getState().runCommand("zoom-fit");
    h.store.getState().placeScale({ fit: 5, real: null, tall: true }, true);
    expect(h.store.getState().phone).toMatchObject({ scale: 5, size: "fit" });
    h.store.getState().runCommand("save");
    await wait(5);
    // the screenshot and the snapshot, each a download
    expect(h.deps.saved.map((d) => d.name)).toEqual([expect.stringMatching(/^screen-\d+\.png$/), "snapshot-0001.snap"]);
    // and the page remembers what it handed to the browser (the test drivers read it)
    expect(h.store.getState().downloads).toEqual(h.deps.saved.map((d) => ({ name: d.name, size: d.blob.size })));
    // Stop asks first: the answer stops it
    h.store.getState().runCommand("close");
    expect(h.store.getState().ask).toEqual({ kind: "stop", key: h.store.getState().phone?.key });
    expect(h.store.getState().phone).not.toBeNull();
    h.store.getState().stop(true);
    expect(h.store.getState().phone).toBeNull();
  });

  it("the size between two scales: Fit drawn at the upper one, a step larger that one whole, a step smaller the lower", async () => {
    const h = await phone();
    const s = () => h.store.getState();
    const m = { fit: 1, between: { n: 2, times: 1.7 }, real: null, tall: true };
    s().placeScale(m, true);
    expect(s().phone).toMatchObject({ scale: 2, size: "fit", measure: { between: { times: 1.7 } } });
    // the room a little narrower: the same scale, another measure
    s().placeScale({ ...m, between: { n: 2, times: 1.6 } }, false);
    expect(s().phone).toMatchObject({ scale: 2, measure: { between: { times: 1.6 } } });
    s().runCommand("zoom-in");
    expect(s().phone).toMatchObject({ scale: 2, size: { n: 2, above: true } });
    s().runCommand("zoom-in");
    expect(s().phone?.scale).toBe(3);
    s().runCommand("zoom-fit");
    s().runCommand("zoom-out");
    expect(s().phone).toMatchObject({ scale: 1, size: { n: 1, above: false } });
    // on the way past it the steps stop at Fit, from either side
    s().runCommand("zoom-in");
    expect(s().phone).toMatchObject({ scale: 2, size: "fit" });
    s().runCommand("zoom-in");
    s().runCommand("zoom-in");
    s().runCommand("zoom-out");
    expect(s().phone).toMatchObject({ scale: 2, size: { n: 2, above: true } });
    s().runCommand("zoom-out");
    expect(s().phone).toMatchObject({ scale: 2, size: "fit" });
  });

  it("the size drawn at the largest scale and shown smaller: a step larger is that scale whole, and the last", async () => {
    const h = await phone();
    const s = () => h.store.getState();
    s().placeScale({ fit: 7, between: { n: 8, times: 7.1 }, real: null, tall: true }, true);
    expect(s().phone).toMatchObject({ scale: 8, size: "fit" });
    s().runCommand("zoom-in");
    expect(s().phone).toMatchObject({ scale: 8, size: { n: 8, above: true } });
    s().runCommand("zoom-in");
    expect(s().phone).toMatchObject({ scale: 8, size: { n: 8, above: true } });
    s().runCommand("zoom-out");
    expect(s().phone?.size).toBe("fit");
  });

  it("the size: a ceiling at or below the fit, kept above it, the real size; kept per phone and orientation", async () => {
    const h = await phone();
    const s = () => h.store.getState();
    const key = s().phone?.key ?? "";
    const real = { n: 3, exact: 3.05, sure: true };
    // the first measure: the options' size (as large as fits), at once
    s().placeScale({ fit: 4, real, tall: true }, false);
    expect(s().phone).toMatchObject({ scale: 4, size: "fit" });
    // a step smaller from the fit: a ceiling — the room shrinking takes it down, its return back up
    s().runCommand("zoom-out");
    expect(s().phone).toMatchObject({ scale: 3, size: { n: 3, above: false } });
    s().placeScale({ fit: 2, real, tall: true }, true);
    expect(s().phone?.scale).toBe(2);
    s().placeScale({ fit: 5, real, tall: true }, false);
    expect(s().phone?.scale, "a larger one waits while the window is dragged").toBe(2);
    s().placeScale({ fit: 5, real, tall: true }, true);
    expect(s().phone?.scale).toBe(3);
    // a step larger than the fit: kept, the room shrinking or not
    s().placeScale({ fit: 3, real, tall: true }, true);
    s().runCommand("zoom-in");
    expect(s().phone).toMatchObject({ scale: 4, size: { n: 4, above: true } });
    s().placeScale({ fit: 2, real, tall: true }, true);
    expect(s().phone?.scale).toBe(4);
    expect(h.deps.prefs.get(`ngfxe.size.${key}.tall`)).toBe("4+");
    // the real size: its step, whatever the room
    s().setScale("real");
    expect(s().phone).toMatchObject({ scale: 3, size: "real" });
    s().placeScale({ fit: 6, real: { n: 2, exact: 2.2, sure: false }, tall: true }, true);
    expect(s().phone?.scale).toBe(2);
    // turned: the wide stage's own size — none kept yet, so the options' —, and back: the tall one's kept
    s().placeScale({ fit: 2, real, tall: false }, false);
    expect(s().phone).toMatchObject({ scale: 2, size: "fit" });
    s().setScale(1);
    s().placeScale({ fit: 6, real, tall: true }, false);
    expect(s().phone).toMatchObject({ scale: 3, size: "real" });
    s().placeScale({ fit: 2, real, tall: false }, false);
    expect(s().phone).toMatchObject({ scale: 1, size: { n: 1, above: false } });
    // the options' size changed: none kept stands over it
    s().setScale(2, true);
    expect(h.deps.prefs.get(`ngfxe.size.${key}.tall`)).toBe("");
    expect(h.deps.prefs.get(`ngfxe.size.${key}.wide`)).toBe("");
  });

  it("a phone whose software is told of its lid: brought there by the machine, the page after it", async () => {
    const h = await runningStore("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
    const s = () => h.store.getState();
    const command = vi.spyOn(h.core, "command");
    expect(s().phone?.status.pose).toBe(0);
    expect(s().phone?.pose).toBeUndefined();
    // where it starts is no news
    expect(s().notice?.text).not.toBe("The phone is closed");
    s().setPose(1);
    expect(command.mock.calls).toEqual([[{ cmd: "pose", pose: 1 }]]);
    expect(s().phone).toMatchObject({ pose: 1, status: { pose: 1 } });
    expect(s().notice).toMatchObject({ text: "The phone is open", error: false });
    // there already, or no such position: nothing asked
    s().setPose(1);
    s().setPose(2);
    expect(command).toHaveBeenCalledTimes(1);
    // the core refuses: the picture stands
    command.mockImplementation(() => undefined);
    s().setPose(0);
    expect(command).toHaveBeenCalledTimes(2);
    expect(s().phone?.pose).toBe(1);
    command.mockRestore();
    // paused, the machine's lid cannot move
    h.core.command({ cmd: "pause" });
    s().setPose(0);
    expect(s().phone?.pose).toBe(1);
    expect(s().notice?.text).toBe("Resume the phone first");
    h.core.command({ cmd: "resume" });
    // the machine's own word, as after a snapshot: followed
    h.core.command({ cmd: "pose", pose: 0 });
    expect(s().phone?.pose).toBe(0);
    expect(s().notice?.text).toBe("The phone is closed");
  });

  it("a phone started again for a change goes on as it was, lid and telephone; by a person's word it starts anew", async () => {
    const h = await runningStore("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
    const s = () => h.store.getState();
    const open = vi.spyOn(h.core, "open");
    s().setPose(1);
    await s().restart("kept", {});
    expect(open.mock.lastCall?.[4]).toEqual({ pose: 1, telephone: true });
    await running(h);
    expect(s().phone?.status.pose).toBe(1);
    // where it is no news either
    expect(s().notice?.text ?? "").not.toMatch(/^The phone is /);
    await s().restart("kept");
    expect(open.mock.lastCall?.[4]).toBeUndefined();
    await running(h);
    expect(s().phone?.status.pose).toBe(0);
    expect(s().notice?.text ?? "").not.toMatch(/^The phone is /);
    // a phone of one shape has nothing to keep
    s().stop(true);
    const bar = await runningStore("phone:everyday", { mock: { tickMs: 20 } });
    const again = vi.spyOn(bar.core, "open");
    await bar.store.getState().restart("kept", {});
    expect(again.mock.lastCall?.[4]).toEqual({});
  });

  it("a phone whose lid is its look's alone: shown so at once, the machine not told", async () => {
    const h = await runningStore("phone:two-pose", { mock: { tickMs: 20, skins: "poses" } });
    const command = vi.spyOn(h.core, "command");
    h.store.getState().setPose(1);
    expect(h.store.getState().phone).toMatchObject({ pose: 1 });
    expect(h.store.getState().phone?.status.pose).toBeUndefined();
    expect(command).not.toHaveBeenCalled();
  });

  it("the size of a phone with one for each pose: each kept for its own", async () => {
    const h = await phone();
    const s = () => h.store.getState();
    const key = s().phone?.key ?? "";
    const at = (pose: string, fit: number) => {
      s().placeScale({ fit, real: null, tall: false, pose }, false);
    };
    // closed as large as fits, open a step smaller than that
    at("closed", 4);
    expect(s().phone).toMatchObject({ scale: 4, size: "fit" });
    at("open", 2);
    s().setScale(1);
    expect(s().phone).toMatchObject({ scale: 1, size: { n: 1, above: false } });
    // closed again: larger at once, its own size
    at("closed", 4);
    expect(s().phone).toMatchObject({ scale: 4, size: "fit" });
    s().setScale(3);
    at("open", 2);
    expect(s().phone?.scale).toBe(1);
    expect(h.deps.prefs.get(`ngfxe.size.${key}.wide`)).toBe("open=1 closed=3");
    s().forgetSizes(key);
    at("closed", 4);
    expect(s().phone).toMatchObject({ scale: 4, size: "fit" });
  });

  it("keeps a notice six seconds, and in the page's diagnosis", async () => {
    const h = await phone();
    const now = vi.spyOn(h.deps, "now").mockReturnValue(1000);
    diag.notices.clear();
    h.store.getState().showNotice({ text: "hello", error: false });
    expect(diag.notices.list()).toEqual([{ at: expect.any(Number) as number, text: "hello", error: false }]);
    const n = h.store.getState().notice;
    expect(n).toMatchObject({ text: "hello", until: 1000 + NOTICE_MS });
    h.store.getState().clearNotice((n?.id ?? 0) + 1);
    expect(h.store.getState().notice).not.toBeNull();
    h.store.getState().clearNotice(n?.id ?? 0);
    expect(h.store.getState().notice).toBeNull();
    now.mockRestore();
  });

  it("reads a key map again and saves one", async () => {
    const h = await phone();
    h.store.getState().runCommand("keymap-reload");
    await wait(0);
    expect(h.store.getState().notice?.text).toBe("The keyboard map was read again");
    const info = await h.store.getState().saveKeymap("[keys]\nQ = nosuchkey\n");
    expect(info.errors[0]).toMatch(/not a key of this phone/);
    expect(h.store.getState().notice).toMatchObject({ error: true });
    expect(h.store.getState().keymap?.errors).toHaveLength(1);
  });
});

describe("a phone's Configure sheet against a library that lands meanwhile", () => {
  it("keeps what a person chose: a library choosing a row anew does not take back the draft, and Save keeps it", async () => {
    const core = createMockCore();
    const listeners = new Map<string, ((payload: unknown) => void)[]>();
    const on = ((event: string, cb: (payload: unknown) => void) => {
      listeners.set(event, [...(listeners.get(event) ?? []), cb]);
      return core.on(event as "library", cb);
    }) as Core["on"];
    const emit = (event: string, payload: unknown) => {
      for (const l of listeners.get(event) ?? []) l(payload);
    };
    const store = createAppStore({ ...core, on }, fakeDeps());
    await store.getState().start();
    for (let i = 0; i < 200 && store.getState().library === null; i++) await wait(10);
    const lib = store.getState().library;
    const key = lib?.phones[0]?.key;
    expect(key).toBeTruthy();
    if (!lib || !key) return;
    store.getState().openSheet({ kind: "configure", key });
    store.getState().setDraft({ scale: 3 });
    // the row chosen before is gone from the library that lands (a scan done, an image become a phone): it chooses a
    // row anew, as it would with no sheet open
    store.setState({ selected: "a row the library no longer lists" });
    emit("library", { ...lib });
    expect(store.getState().selected).not.toBe("a row the library no longer lists");
    expect(store.getState().draft.scale).toBe(3);
    // Save: the configuration kept is the one chosen, and a Start straight after runs with it
    store.getState().saveConfig(key, store.getState().draft, "hle");
    expect(store.getState().library?.options.find(([k]) => k === key)?.[1].scale).toBe(3);
  });

  it("still brings a row's options where no one is editing the draft", async () => {
    const core = createMockCore();
    const listeners = new Map<string, ((payload: unknown) => void)[]>();
    const on = ((event: string, cb: (payload: unknown) => void) => {
      listeners.set(event, [...(listeners.get(event) ?? []), cb]);
      return core.on(event as "library", cb);
    }) as Core["on"];
    const store = createAppStore({ ...core, on }, fakeDeps());
    await store.getState().start();
    for (let i = 0; i < 200 && store.getState().library === null; i++) await wait(10);
    const lib = store.getState().library;
    if (!lib) throw new Error("no library");
    store.setState({ selected: "a row the library no longer lists", draft: { ...store.getState().draft, scale: 7 } });
    for (const l of listeners.get("library") ?? []) l({ ...lib });
    expect(store.getState().draft.scale).not.toBe(7);
  });
});

describe("a Save the core has not listed yet", () => {
  /** The store over the demo core, its listings and notices played by the test as well, and what each start asks. */
  async function saving() {
    const core = createMockCore({ tickMs: 20 });
    const listeners = new Map<string, ((payload: unknown) => void)[]>();
    const on = ((event: string, cb: (payload: unknown) => void) => {
      listeners.set(event, [...(listeners.get(event) ?? []), cb]);
      return core.on(event as "library", cb);
    }) as Core["on"];
    const emit = (event: string, payload: unknown) => {
      for (const l of listeners.get(event) ?? []) l(payload);
    };
    const asked: PhoneOptions[] = [];
    const open: Core["open"] = (key, options, from) => {
      asked.push({ ...options });
      return core.open(key, options, from);
    };
    const store = createAppStore({ ...core, on, open }, fakeDeps());
    await store.getState().start();
    for (let i = 0; i < 200 && store.getState().library === null; i++) await wait(10);
    const before = structuredClone(store.getState().library);
    if (!before) throw new Error("no library");
    return { store, emit, asked, before };
  }

  it("starts with the options saved: a listing the core made before it kept them, landing after the Save, takes nothing back", async () => {
    const { store, emit, asked, before } = await saving();
    const key = "phone:everyday";
    const was = before.options.find(([k]) => k === key)?.[1].scale;
    const scale = was === 3 ? 4 : 3;
    store.getState().openSheet({ kind: "configure", key });
    store.getState().saveConfig(key, { ...store.getState().draft, scale }, "hle");
    // a listing of before the Save, still on its way as Save was pressed
    emit("library", structuredClone(before));
    await store.getState().startPhone(key);
    expect(asked.at(-1)?.scale).toBe(scale);
  });

  it("waits no more once the core's own listing carries the options saved (Save's refresh)", async () => {
    const { store, before } = await saving();
    const key = "phone:everyday";
    const scale = before.options.find(([k]) => k === key)?.[1].scale === 3 ? 4 : 3;
    store.getState().saveConfig(key, { ...store.getState().draft, scale }, "hle");
    expect(Object.keys(store.getState().savesWaiting)).toEqual([key]);
    for (let i = 0; i < 200 && Object.keys(store.getState().savesWaiting).length > 0; i++) await wait(10);
    expect(store.getState().savesWaiting).toEqual({});
    expect(diag.saves.list().at(-1)).toMatchObject({ key, how: "kept" });
    expect(store.getState().library?.options.find(([k]) => k === key)?.[1].scale).toBe(scale);
  });

  it("says the options were not kept when the core says so of that phone, and shows its own again", async () => {
    const { store, emit, before } = await saving();
    const key = "phone:everyday";
    const was = before.options.find(([k]) => k === key)?.[1];
    const scale = was?.scale === 3 ? 4 : 3;
    store.getState().saveConfig(key, { ...store.getState().draft, scale }, "hle");
    emit("notice", { text: "the disk is full", error: true, options_not_kept: key });
    expect(store.getState().savesWaiting).toEqual({});
    expect(store.getState().message).toEqual({
      text: "Options not kept for Everyday phone: the disk is full",
      error: true,
    });
    expect(store.getState().library?.options.find(([k]) => k === key)?.[1].scale).toBe(was?.scale);
    expect(diag.saves.list().at(-1)).toMatchObject({ key, how: "failed" });
  });

  it("waits on through an error of anything else, and through another phone's options not kept", async () => {
    const { store, emit, before } = await saving();
    const key = "phone:everyday";
    const scale = before.options.find(([k]) => k === key)?.[1].scale === 3 ? 4 : 3;
    store.getState().saveConfig(key, { ...store.getState().draft, scale }, "hle");
    // a phone taken over in another tab, a state not kept: errors that are no Save's
    emit("notice", { text: "This phone was taken over in another tab.", error: true });
    emit("notice", { text: "This phone's state is not being kept: the storage refused it", error: true });
    // another phone's options not kept
    emit("notice", { text: "the disk is full", error: true, options_not_kept: "phone:another" });
    expect(Object.keys(store.getState().savesWaiting)).toEqual([key]);
    expect(store.getState().library?.options.find(([k]) => k === key)?.[1].scale).toBe(scale);
  });

  it("waits on through a start's own options write said refused: a plain error, no Save's", async () => {
    const { store, emit, before } = await saving();
    const key = "phone:everyday";
    const scale = before.options.find(([k]) => k === key)?.[1].scale === 3 ? 4 : 3;
    store.getState().saveConfig(key, { ...store.getState().draft, scale }, "hle");
    // what a phone's start says of an options file the storage refused (no phone named as its options not kept)
    emit("notice", {
      text: "phones/everyday/options.toml: The operation failed because it would cause the application to exceed its storage quota.",
      error: true,
    });
    expect(Object.keys(store.getState().savesWaiting)).toEqual([key]);
    expect(store.getState().library?.options.find(([k]) => k === key)?.[1].scale).toBe(scale);
  });

  it("ends when its phone closes unasked (taken over in another tab): the next listing stands, even one of before", async () => {
    const { store, emit } = await saving();
    const key = "phone:everyday";
    await store.getState().startPhone(key);
    for (let i = 0; i < 400 && store.getState().phone?.state !== "running"; i++) await wait(10);
    // a Save while it runs; the listing as it stood then is what the other tab starts the phone with, and writes
    const atSave = structuredClone(store.getState().library);
    if (!atSave) throw new Error("no library");
    const was = atSave.options.find(([k]) => k === key)?.[1].scale;
    const scale = was === 5 ? 6 : 5;
    store.getState().saveConfig(key, { ...store.getState().draft, scale }, "hle");
    expect(Object.keys(store.getState().savesWaiting)).toEqual([key]);
    // the core closes it unasked: the Save ends there, the library showing what the core last listed
    emit("state", "closed");
    expect(store.getState().phone).toBeNull();
    expect(store.getState().savesWaiting).toEqual({});
    expect(diag.saves.list().at(-1)).toMatchObject({ key, how: "elsewhere" });
    expect(store.getState().library?.options.find(([k]) => k === key)?.[1].scale).toBe(was);
    // the other tab's listing, its options those of before the Save: it stands
    emit("library", structuredClone(atSave));
    expect(store.getState().library?.options.find(([k]) => k === key)?.[1].scale).toBe(was);
  });
});

describe("a plug kept while the phone ran, the phone started again just after Stop", () => {
  it("starts with it: a listing the core made before it kept the plug, landing late, takes nothing back", async () => {
    const core = createMockCore({ tickMs: 20 });
    const listeners = new Map<string, ((payload: unknown) => void)[]>();
    const on = ((event: string, cb: (payload: unknown) => void) => {
      listeners.set(event, [...(listeners.get(event) ?? []), cb]);
      return core.on(event as "library", cb);
    }) as Core["on"];
    const emit = (event: string, payload: unknown) => {
      for (const l of listeners.get(event) ?? []) l(payload);
    };
    // what each start asks for
    const asked: PhoneOptions[] = [];
    const open: Core["open"] = (key, options, from) => {
      asked.push({ ...options });
      return core.open(key, options, from);
    };
    const store = createAppStore({ ...core, on, open }, fakeDeps());
    await store.getState().start();
    for (let i = 0; i < 200 && store.getState().library === null; i++) await wait(10);
    const key = "phone:everyday";
    // the listing as it stood before the plug: one the core made then, still on its way
    const before = structuredClone(store.getState().library);
    if (!before) throw new Error("no library");
    await store.getState().startPhone(key);
    for (let i = 0; i < 400 && store.getState().phone?.status.powered !== true; i++) await wait(10);
    store.getState().phoneCommand({ cmd: "plug", connector: "pop-port", accessory: "car-kit" });
    for (let i = 0; i < 200 && store.getState().phone?.options.pop_port !== "car-kit"; i++) await wait(10);
    expect(store.getState().phone?.options.pop_port).toBe("car-kit");
    emit("library", before);
    // stopped, and started again at once: the close's own listing not yet in
    store.getState().stop(true);
    expect(store.getState().closing).toBe(true);
    await store.getState().startPhone(key);
    expect(asked.at(-1)?.pop_port).toBe("car-kit");
    for (let i = 0; i < 400 && store.getState().phone?.status.attached[1] !== "car-kit"; i++) await wait(10);
    expect(store.getState().phone?.status.attached[1]).toBe("car-kit");
  });
});

describe("a slider moved on the running phone just before Stop", () => {
  it.each([
    ["a setting of its world", { sensors: { heading: 900 } }],
    ["how strongly its display's glass shows", { lcd_strength: 40 }],
  ])("keeps %s with the phone: Stop does not wait for it to settle", async (_, moved) => {
    const store = createAppStore(createMockCore({ tickMs: 20 }), fakeDeps());
    await store.getState().start();
    for (let i = 0; i < 200 && store.getState().library === null; i++) await wait(10);
    const key = "phone:everyday";
    await store.getState().startPhone(key);
    for (let i = 0; i < 400 && store.getState().phone?.status.powered !== true; i++) await wait(10);
    store.getState().changeRunning(moved);
    expect(store.getState().phone?.options).toMatchObject(moved);
    store.getState().stop(true);
    for (let i = 0; i < 200 && store.getState().closing; i++) await wait(10);
    expect(store.getState().library?.options.find(([k]) => k === key)?.[1]).toMatchObject(moved);
  });
});
