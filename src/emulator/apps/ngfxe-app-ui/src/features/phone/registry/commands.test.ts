// SPDX-License-Identifier: MPL-2.0
// The commands' registry as a matrix: what each placement shows for a running phone's state, from the same
// registrations. A registration placed in several placements is one command in each, with the same words and action;
// one placed in one alone is in no other; a registration added to the list appears in every placement it names, with
// nothing else to edit; the appearance is the View sheet's Appearance group's alone, never the menu bar's (the top
// bar's Settings has it).

import { UsersIcon } from "lucide-react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ANDROID_DOWNLOAD, PHONE_VOTE, REPOSITORY, ROADMAP_URL } from "@ngfxe/brand/project";
import { FAMILIES } from "@ngfxe/core";
import { StopIcon } from "@ngfxe/ui-kit/components/stop-icon";
import type { MockOptions } from "../../../core/mock";
import type { Face, ReceivedView } from "../../../core/types";
import { type Harness, runningStore, started } from "../../../test/harness";
import { COMMANDS, itemsFor, PLACEMENTS, titleOf, type Ctx, type Placement, type Registration } from "./commands";
import { sectionsShown } from "./sections";

let h: Harness | null = null;

async function phone(key = "phone:everyday", mock?: MockOptions): Promise<Harness> {
  const made = await runningStore(key, mock && { mock });
  h = made;
  return made;
}

afterEach(() => {
  h?.store.getState().stop(true);
  h = null;
});

const ctx = (s: Harness, more: Partial<Ctx> = {}): Ctx => ({
  s: s.store.getState(),
  full: false,
  narrow: false,
  links: { site: null },
  ...more,
});

/** A placement's items, by their ids. */
const ids = (p: Placement, c: Ctx) => itemsFor(p, c).flatMap((g) => g.items.map((i) => i.id));

describe("the commands' registry", () => {
  it("places nothing while no phone runs", async () => {
    const s = await started();
    for (const p of PLACEMENTS) {
      expect(itemsFor(p, ctx(s))).toEqual([]);
    }
  });

  it("says what the power key switches, greyed where the phone leaves it unanswered", async () => {
    const power = (c: Ctx) =>
      itemsFor("palette", c)
        .flatMap((g) => g.items)
        .filter((i) => i.id === "power" || i.id === "power-tap")
        .map((i) => [i.words, i.disabled ?? false, i.hint]);
    const tap = "Tap the power key (Profiles)";
    const bar = await phone();
    expect(power(ctx(bar))).toEqual([
      ["Switch on or off", false, undefined],
      [tap, false, undefined],
    ]);
    bar.store.getState().stop(true);
    const s = await runningStore("phone:communicator", { mock: { skins: "communicator" } });
    h = s;
    s.store.getState().setPose(1);
    const wait = "Close lid first";
    expect(power(ctx(s))).toEqual([
      ["Telephone on or off", true, wait],
      [tap, true, wait],
    ]);
    s.store.getState().setPose(0);
    expect(power(ctx(s))).toEqual([
      ["Telephone on or off", false, undefined],
      [tap, false, undefined],
    ]);
    s.store.getState().stop(true);
    // one that opens a list by its key: the same two
    const wide = await runningStore("phone:wide", { mock: { skins: "wide" } });
    h = wide;
    expect(power(ctx(wide))).toEqual([
      ["Switch on or off", false, undefined],
      [tap, false, undefined],
    ]);
  });

  it("has the phone's content onto it, then off it, and finds both by their former names", async () => {
    const s = await phone();
    s.store.setState({ content: { ...s.store.getState().content, available: true } });
    for (const p of ["menubar", "palette"] as const) {
      const all = itemsFor(p, ctx(s)).flatMap((g) => g.items);
      const at = all.findIndex((i) => i.id === "install");
      const four = all.slice(at, at + 4);
      expect(four.map((i) => i.words)).toEqual([
        "Install content…",
        "Install queue",
        "Export all content…",
        "Phone content",
      ]);
      expect(four[2]?.keywords).toContain("export everything");
      expect(four[3]?.keywords).toContain("phone files");
    }
  });

  it("names the card's entry for both ways where the phone can send to the PC", async () => {
    const s = await phone();
    const words = (came: ReceivedView | null) => {
      s.store.setState({ content: { ...s.store.getState().content, available: true, came } });
      return (["menubar", "palette"] as const).map(
        (p) =>
          itemsFor(p, ctx(s))
            .flatMap((g) => g.items)
            .find((i) => i.id === "queue")?.words,
      );
    };
    expect(words(null)).toEqual(["Install queue", "Install queue"]);
    expect(words({ pc: "ngfxe PC", files: [] })).toEqual(["Send and receive files", "Send and receive files"]);
  });

  it("finds the network's messages to the phone by the text message", async () => {
    const s = await phone();
    const sms = itemsFor("palette", ctx(s))
      .flatMap((g) => g.items)
      .find((i) => i.id === "sms");
    expect(sms?.words).toBe("Incoming message…");
    expect(sms?.keywords).toContain("text message");
  });

  it("feeds each placement it names from one registration: the same words, the same action", async () => {
    const s = await phone();
    const c = ctx(s);
    // full screen: in the desktop's menus, the palette, the desktop's stage View menu and the phone's View sheet
    const immersive = (p: Placement) => itemsFor(p, c).find((g) => g.id === "immersive");
    for (const p of ["menubar", "palette", "stage", "view"] as const) {
      expect(immersive(p)?.items.map((i) => [i.id, i.words, i.on])).toEqual([["immersive", "Full screen", false]]);
    }
    expect(immersive("more")).toBeUndefined();
    // the screen's size: the menus' submenu, the palette's two, the phone's View sheet's stepper — its steps at its
    // ends (the menus' Larger and Smaller screen), its choices between
    const size = (p: Placement) => itemsFor(p, c).find((g) => g.id === "size");
    expect(size("view")?.compact).toBe("stepper");
    expect(size("view")?.items.map((i) => [i.id, i.step ?? null, i.short ?? null])).toEqual([
      ["size-less", -1, null],
      ["fit", null, "Fit"],
      ["real", null, "Real"],
      ["size-more", 1, null],
    ]);
    expect(size("palette")?.items.map((i) => i.id)).toEqual(["fit", "real"]);
    // and each runs the store's own command: the stepper's more end a step larger
    const before = s.store.getState().phone?.scale ?? 0;
    size("view")?.items.at(-1)?.run();
    expect(s.store.getState().phone?.scale).toBe(before + 1);
    // the key map: the desktop's Help menu, the palette and the phone's sheet's ⋯
    const help = (p: Placement) =>
      itemsFor(p, c)
        .find((g) => g.id === "keymap")
        ?.items.map((i) => i.words);
    expect(help("menubar")).toEqual(["Keyboard map", "Reload keyboard map", "Edit keyboard map…"]);
    expect(help("more")).toEqual(help("menubar"));
    expect(help("palette")).toEqual(help("menubar"));
    // the quick guide: the Help menu's first, a group of its own, in the palette and the sheet's ⋯ too; it opens its
    // dialog
    for (const p of ["menubar", "palette", "more"] as const) {
      const first = itemsFor(p, c).find((g) => g.menu === "Help");
      expect(first?.id).toBe("guide");
      expect(first?.items.map((i) => i.words)).toEqual(["Quick guide"]);
    }
    expect(itemsFor("view", c).some((g) => g.id === "guide")).toBe(false);
    itemsFor("menubar", c)
      .find((g) => g.id === "guide")
      ?.items[0]?.run();
    expect(s.store.getState().dialog).toBe("guide");
  });

  it("keeps the project's pages in one group at Help's end: GitHub, the vote, the roadmap and Try other projects on both hosts", async () => {
    const s = await phone();
    const pages = (p: Placement, links: Ctx["links"]) => {
      const help = itemsFor(p, ctx(s, { links })).filter((g) => g.menu === "Help");
      return help.at(-1)?.items.map((i) => [i.id, i.href ?? null, i.external ?? false]);
    };
    const vote = ["vote", PHONE_VOTE, true];
    const roadmap = ["roadmap", ROADMAP_URL, true];
    // *Try other projects*: its dialog, no address of its own
    const emulators = ["emulators", null, false];
    const source = ["source", REPOSITORY, true];
    for (const p of ["menubar", "more"] as const) {
      // a hosted app: its website, the source, the vote, the roadmap and *Try other projects*; a browser with no
      // site: all but the website
      expect(pages(p, { site: "https://dev.ngfxe.com" })).toEqual([
        ["site", "https://dev.ngfxe.com", false],
        source,
        vote,
        roadmap,
        emulators,
      ]);
      expect(pages(p, { site: null })).toEqual([source, vote, roadmap, emulators]);
      // the desktop app: the source, the vote and the roadmap (its window hands a new tab to the system's browser) and
      // *Try other projects*; no website (it has no tab to leave for one)
      expect(pages(p, null)).toEqual([source, vote, roadmap, emulators]);
    }
    // a browser on Android: the Android app's download first, in a new tab
    expect(pages("menubar", { site: null, android: true })).toEqual([
      ["android", ANDROID_DOWNLOAD, true],
      source,
      vote,
      roadmap,
      emulators,
    ]);
    // not while a phone runs that the app doesn't
    const theirs = FAMILIES[0]?.table.models[0]?.product ?? "";
    const { library } = s.store.getState();
    if (library === null) throw new Error("no library");
    s.store.setState({ library: { ...library, phones: library.phones.map((p) => ({ ...p, product: theirs })) } });
    expect(pages("menubar", { site: null, android: true })).toEqual([source, vote, roadmap, emulators]);
    s.store.setState({ library });
    // *Try other projects* opens its dialog, in the menu's words (its sign the palette's alone: a menu draws words)
    const item = itemsFor("menubar", ctx(s))
      .filter((g) => g.menu === "Help")
      .at(-1)
      ?.items.find((i) => i.id === "emulators");
    expect(item?.words).toBe("Try other projects");
    expect(item?.icon).toBe(UsersIcon);
    item?.run();
    expect(s.store.getState().dialog).toBe("emulators");
  });

  it("chooses the Pop-Port in a submenu of its own, a row where there is none; the headset's button greyed, said why", async () => {
    const s = await phone();
    const group = (id: string, more: Partial<Ctx> = {}) => itemsFor("menubar", ctx(s, more)).find((g) => g.id === id);
    const item = (id: string) => group("connectors")?.items.find((i) => i.id === id);
    const choices = () => group("pop-port")?.items.map((i) => [i.words, i.on]);
    const status = (patch: Partial<NonNullable<ReturnType<typeof s.store.getState>["phone"]>["status"]>) => {
      const p = s.store.getState().phone;
      if (p) s.store.setState({ phone: { ...p, status: { ...p.status, ...patch } } });
    };
    const line = (accessory: string | null) => {
      const p = s.store.getState().phone;
      if (p) status({ attached: p.status.attached.map((a, i) => (i === 1 ? accessory : a)) });
    };
    // Connectors: the plugs apart from the Pop-Port's, and the headset's button
    expect(group("connectors")?.items.map((i) => i.words)).toEqual(["Charger", "SIM card", "Press the headset button"]);
    // the Pop-Port: its own submenu, saying what is in, none chosen; the button greyed with the row's words
    expect(group("pop-port")?.sub).toEqual({ title: "Pop-Port", aside: "None" });
    expect(choices()).toEqual([
      ["None", true],
      ["Headset", false],
      ["USB cable", false],
      ["Identified headset", false],
      ["Car kit", false],
    ]);
    expect(group("pop-port-row")).toBeUndefined();
    expect([item("headset-button")?.disabled, item("headset-button")?.hint]).toEqual([true, "No headset"]);
    // the identified headset on the line: chosen alone; its button works
    line("identified-headset");
    expect(choices()?.filter(([, on]) => on === true)).toEqual([["Identified headset", true]]);
    expect([item("headset-button")?.disabled, item("headset-button")?.hint]).toEqual([false, undefined]);
    // the car kit has none
    line("car-kit");
    expect([item("headset-button")?.disabled, item("headset-button")?.hint]).toEqual([true, "No headset"]);
    // the basic headset: the button works
    line("headset");
    status({ headset: true });
    expect(choices()?.filter(([, on]) => on === true)).toEqual([["Headset", true]]);
    expect([item("headset-button")?.disabled, item("headset-button")?.hint]).toEqual([false, undefined]);
    // menus with no submenus (a tablet's, a narrow window's): one row saying what is in, which opens Actions there
    for (const more of [{ flat: true }, { narrow: true }]) {
      expect(group("pop-port", more)).toBeUndefined();
      expect(group("pop-port-row", more)?.items.map((i) => i.words)).toEqual(["Pop-Port: Headset…"]);
    }
    group("pop-port-row", { flat: true })?.items[0]?.run();
    expect(s.store.getState().menu).toMatchObject({ section: "actions" });
  });

  it("has a phone with Bluetooth's headset near it at a click, and its button once the phone took it up", async () => {
    const s = await phone();
    const cmd = vi.fn();
    s.core.headset = cmd;
    const items = () => {
      const group = itemsFor("menubar", ctx(s)).find((g) => g.id === "connectors");
      return group?.items.filter((i) => i.id.startsWith("bluetooth-")) ?? [];
    };
    expect(items()).toEqual([]);
    const p = s.store.getState().phone;
    if (p) s.store.setState({ phone: { ...p, face: { ...p.face, bluetooth: true } } });
    expect(items().map((i) => [i.words, i.on])).toEqual([["Bluetooth headset", false]]);
    items()[0]?.run();
    expect(cmd.mock.calls).toEqual([[{ op: "near", on: true }]]);
    expect(s.store.getState().phone?.options.bluetooth_headset).toBe(true);
    const button = () => items()[1];
    expect([items()[0]?.on, button()?.disabled, button()?.hint]).toEqual([true, true, "Not connected"]);
    const { content } = s.store.getState();
    s.store.setState({ content: { ...content, headset: { near: true, connected: true, call: false } } });
    expect([button()?.disabled, button()?.hint]).toEqual([false, undefined]);
    button()?.run();
    expect(cmd).toHaveBeenLastCalledWith({ op: "press" });
    items()[0]?.run();
    expect(cmd).toHaveBeenLastCalledWith({ op: "near", on: false });
    expect(items()).toHaveLength(1);
  });

  it("keeps a registration placed in one placement out of the others, and an item to its own", async () => {
    const s = await phone();
    const c = ctx(s);
    // the connectors: the Phone menu's submenu alone
    expect(itemsFor("menubar", c).some((g) => g.id === "connectors")).toBe(true);
    // Privacy: the phone's sheet's ⋯ alone (the top bar has it in plain view, the palette its own), its word alone
    expect(
      itemsFor("more", c)
        .find((g) => g.id === "privacy")
        ?.items.map((i) => [i.words, i.icon]),
    ).toEqual([["Privacy", undefined]]);
    for (const p of ["menubar", "palette", "view"] as const)
      expect(itemsFor(p, c).some((g) => g.id === "privacy")).toBe(false);
    for (const p of ["palette", "view", "more"] as const)
      expect(itemsFor(p, c).some((g) => g.id === "connectors")).toBe(false);
    // the screen's scales: the menus' submenu alone; as large as fits and the real size everywhere the size is
    expect(ids("menubar", c)).toEqual(expect.arrayContaining(["fit", "real", "scale-1", "scale-2"]));
    expect(ids("view", c)).toEqual(expect.arrayContaining(["fit", "real"]));
    expect(ids("view", c).some((i) => i.startsWith("scale-"))).toBe(false);
    // on a narrow window the menus have no submenu: the scales are left out
    expect(ids("menubar", ctx(s, { narrow: true })).some((i) => i.startsWith("scale-"))).toBe(false);
    // the palette's sections are its own
    expect(ids("palette", c)).toEqual(expect.arrayContaining(sectionsShown(false).map((x) => `menu-${x.id}`)));
    expect(ids("menubar", c).some((i) => i.startsWith("menu-"))).toBe(false);
  });

  it("has no word in View of the ways a phone is shown for a phone with one", async () => {
    const view = (p: Placement, c: Ctx) =>
      itemsFor(p, c)
        .filter((g) => g.menu === "View")
        .map((g) => [g.id, g.items.map((i) => i.words).join("|")]);
    const s = await phone();
    const sides = "Front|Back|Left|Right";
    const kept = [
      ["look", "Phone drawing|Generic"],
      ["views", sides],
    ];
    for (const narrow of [false, true]) {
      const fit = narrow ? "Fit (1×)" : "Fit";
      expect(view("view", ctx(s, { narrow }))).toEqual([
        ["immersive", "Full screen"],
        ["size", `Smaller screen|${fit}|Real size (not measured)|Larger screen`],
        ...kept,
      ]);
      expect(view("stage", ctx(s, { narrow }))).toEqual([
        ["immersive", "Full screen"],
        ...kept,
        ["only-view", sides],
        ["stage", "Minimal|Screen light"],
        ["stage-light", "Strength and saturation…"],
      ]);
      // beside the size's name in a sheet the figure alone: *Fit* is in its row
      const size = itemsFor("view", ctx(s, { narrow })).find((g) => g.id === "size");
      expect(size?.sub).toEqual({ title: "Screen size", aside: narrow ? "1×" : "Fit (1×)" });
      expect(view("menubar", ctx(s, { narrow })).map(([id]) => id)).toEqual([
        "immersive",
        "zoom",
        "size",
        "look",
        "views",
        "only-view",
      ]);
    }
  });

  it("places nothing but in its placements: the menus, the palette, the View sheet and menu, the sheet's ⋯", async () => {
    const s = await phone();
    const c = ctx(s);
    for (const r of COMMANDS) {
      for (const at of r.at) expect(PLACEMENTS).toContain(at);
      for (const i of r.items(c)) for (const at of i.at ?? []) expect(PLACEMENTS).toContain(at);
    }
    // the desktop's panel has no menu of its own
    expect(PLACEMENTS).not.toContain("panel");
  });

  it("keeps the appearance in one place a window: the View sheet's Appearance group, the stage in the stage's menu", async () => {
    const s = await phone();
    s.store.getState().setStage("minimal");
    const c = ctx(s);
    const groups = (p: Placement) => itemsFor(p, c).map((g) => g.id);
    // the View sheet: its view things, then its Appearance group, in the Settings menu's order and words
    expect(groups("view")).toEqual(["immersive", "size", "look", "views"]);
    const appearance = itemsFor("appearance", c);
    expect(appearance.map((g) => [g.id, g.label, g.compact])).toEqual([
      ["theme", "Theme", "segments"],
      ["accent", "Accent", "select"],
      ["stage", "Stage", "segments"],
    ]);
    expect(appearance.find((g) => g.id === "stage")?.items.map((i) => i.words)).toEqual(["Minimal", "Screen light"]);
    // none in the menu bar: the top bar's Settings holds them
    for (const id of ["theme", "accent", "stage", "stage-light"]) expect(groups("menubar")).not.toContain(id);
    // the stage's own menu: the stage, then its light's strength, which opens under every stage
    expect(groups("stage").slice(-2)).toEqual(["stage", "stage-light"]);
    expect(itemsFor("stage", c).find((g) => g.id === "stage-light")?.items[0]?.disabled).toBeUndefined();
  });

  it("gives Stop the sign every Stop has", async () => {
    const s = await phone();
    const stop = itemsFor("palette", ctx(s))
      .flatMap((g) => g.items)
      .find((i) => i.id === "close");
    expect(stop?.icon).toBe(StopIcon);
  });

  it("says a command standing alone in its own words, a choice's with its label", async () => {
    const s = await phone();
    const c = ctx(s);
    const find = (p: Placement, id: string) => {
      for (const g of itemsFor(p, c)) for (const i of g.items) if (i.id === id) return titleOf(g, i);
      return null;
    };
    expect(find("palette", "close")).toBe("Stop the phone…");
    expect(find("palette", "speed-realtime")).toBe("Speed: Realtime");
    expect(find("palette", "immersive")).toBe("Full screen");
    // a choice in force, and the shortcut beside the one it would choose
    const speed = itemsFor("menubar", c).find((g) => g.id === "speed");
    expect(speed?.items.map((i) => [i.words, i.on])).toEqual([
      ["Realtime", true],
      ["Unlimited", false],
    ]);
    expect(speed?.items[0]?.shortcut).toBeUndefined();
  });

  it("shows no shortcut that the phone's own keyboard takes: with Ctrl, or Alt, Shift and a letter", async () => {
    const s = await runningStore("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
    h = s;
    const keys = () => itemsFor("menubar", ctx(s)).flatMap((g) => g.items.flatMap((i) => i.shortcut ?? []));
    // open, with its keyboard: the lid's key is left
    s.store.getState().setPose(1);
    expect(keys()).toEqual(["F8"]);
    s.store.getState().setPose(0);
    expect(keys()).toEqual(expect.arrayContaining(["Alt+Shift+P", "Ctrl+S"]));
  });

  it("offers the operator's settings by what they carry: push-to-talk's on a phone with the key, with the service", async () => {
    const s = await phone();
    const state = s.store.getState();
    const p = state.phone;
    if (p === null) throw new Error("no phone");
    const sent: unknown[] = [];
    const as = (keys: string[], poc: boolean): Ctx =>
      ctx(s, {
        s: {
          ...state,
          phone: { ...p, face: { ...p.face, names: keys }, options: { ...p.options, network: true, poc } },
          phoneCommand: (c) => {
            sent.push(c);
          },
        },
      });
    const settings = (c: Ctx) =>
      itemsFor("menubar", c)
        .find((g) => g.id === "network")
        ?.items.filter((i) => i.id.startsWith("settings"))
        .map((i) => [i.id, i.words]);
    const plain = [
      ["settings", "Send internet settings"],
      ["settings-mms", "Send multimedia settings"],
      ["settings-mail", "Send e-mail settings"],
      ["settings-sync", "Send Sync settings"],
      ["settings-all", "Send all settings"],
    ];
    expect(settings(as(p.face.names, true))).toEqual(plain);
    expect(settings(as([...p.face.names, "ptt"], false))).toEqual(plain);
    const ptt = as([...p.face.names, "ptt"], true);
    expect(settings(ptt)).toEqual([plain[0], plain[1], ["settings-ptt", "Send PTT settings"], ...plain.slice(2)]);
    // each asks for its own, in the palette too
    for (const i of itemsFor("palette", ptt).flatMap((g) => g.items.filter((x) => x.id.startsWith("settings")))) {
      i.run();
    }
    expect(sent).toEqual(["internet", "mms", "ptt", "mail", "sync", "all"].map((what) => ({ cmd: "settings", what })));
  });

  it("leaves out what the phone can never use, by its face's abilities, and nothing else", async () => {
    const s = await phone();
    const state = s.store.getState();
    const p = state.phone;
    if (p === null || state.info === null) throw new Error("no phone");
    // a host that installs content and has cameras and microphones of its own
    const info = { ...state.info, capabilities: [...state.info.capabilities, "host_capture" as const] };
    const able = (abilities: Partial<Face["abilities"]>, files = true): Ctx =>
      ctx(s, {
        s: {
          ...state,
          info,
          content: { ...state.content, available: true },
          phone: { ...p, face: { ...p.face, files, abilities: { ...p.face.abilities, ...abilities } } },
        },
      });
    const lost = (abilities: Partial<Face["abilities"]>, files = true) =>
      (["menubar", "palette"] as const).map((at) => {
        const left = ids(at, able(abilities, files));
        return ids(at, able({})).filter((i) => !left.includes(i));
      });
    expect(lost({ multimedia: false })).toEqual([
      ["mms", "mms-sent", "settings-mms"],
      ["mms", "mms-sent", "settings-mms"],
    ]);
    // a phone whose e-mail program takes no settings keeps the rest of it; one without a program has none
    expect(lost({ mail: "typed" })).toEqual([["settings-mail"], ["settings-mail"]]);
    expect(lost({ mail: "no" })).toEqual([
      ["mail", "mail-sent", "settings-mail"],
      ["mail", "mail-sent", "settings-mail"],
    ]);
    // the window stays: a computer synchronises this phone, whatever program of its own it has
    expect(lost({ sync: "no" })).toEqual([["settings-sync"], ["settings-sync"]]);
    // one kind left: no command for them all
    expect(lost({ multimedia: false, mail: "no", sync: "no" })[0]).toContain("settings-all");
    expect(lost({ java: false })).toEqual([["ota"], ["ota"]]);
    expect(lost({ content: false })).toEqual([
      ["install", "queue"],
      ["install", "queue"],
    ]);
    expect(lost({ camera: false })).toEqual([["camera-own"], []]);
    // a phone without a file system has its lists to save; one whose files no reader knows has nothing said of it
    expect(lost({ files: false }, false)).toEqual([[], []]);
    expect(lost({}, false)).toEqual([
      ["export-files", "phone-files"],
      ["export-files", "phone-files"],
    ]);
    // Status's group, by what it has left
    const media = (c: Ctx) =>
      itemsFor("palette", c)
        .flatMap((g) => g.items)
        .find((i) => i.id === "menu-media")?.words;
    expect([media(able({})), media(able({ camera: false }))]).toEqual([
      "Menu: Status › Camera and microphone",
      "Menu: Status › Microphone",
    ]);
  });

  it("offers the precise pen to a finger on a display that takes touch, for this phone alone", async () => {
    const s = await phone("phone:wide", { tickMs: 20, skins: "wide" });
    const offered = (more: Partial<Ctx>) => ids("view", ctx(s, more)).includes("precise-pen");
    expect([offered({ finger: true }), offered({ finger: false }), offered({})]).toEqual([true, false, false]);
    const pen = () =>
      itemsFor("view", ctx(s, { finger: true }))
        .flatMap((g) => g.items)
        .find((i) => i.id === "precise-pen");
    expect(pen()).toMatchObject({ words: "Precise pen", on: false });
    pen()?.run();
    expect(pen()).toMatchObject({ on: true });
    expect([...s.store.getState().precisePens]).toEqual([s.store.getState().phone?.key]);
    s.store.getState().stop(true);
    expect(ids("view", ctx(await phone(), { finger: true }))).not.toContain("precise-pen");
  });

  it("offers the display's words on the command keys to a phone's window, for a phone with such keys alone", async () => {
    const s = await phone("phone:communicator", { tickMs: 20, skins: "communicator" });
    const row = (more: Partial<Ctx>) =>
      itemsFor("view", ctx(s, more))
        .flatMap((g) => g.items)
        .find((i) => i.id === "command-words");
    expect(row({ narrow: false })).toBeUndefined();
    expect(row({ narrow: true })).toMatchObject({ words: "Words on command keys", on: false });
    row({ narrow: true })?.run();
    expect(row({ narrow: true })).toMatchObject({ on: true });
    expect(s.store.getState().commandWords).toEqual({ "phone:communicator": true });
    s.store.getState().stop(true);
    const other = await phone("phone:wide", { tickMs: 20, skins: "wide" });
    expect(ids("view", ctx(other, { narrow: true }))).not.toContain("command-words");
  });

  it("offers a registration added to the list in every placement it names, with nothing else to edit", async () => {
    const s = await phone();
    const added: Registration = {
      id: "added",
      menu: "Help",
      kind: "actions",
      at: ["menubar", "palette", "view", "more"],
      items: () => [{ id: "added", words: "A command added once", run: () => undefined }],
    };
    for (const p of ["menubar", "palette", "view", "more"] as const) {
      const placed = itemsFor(p, ctx(s), [...COMMANDS, added]);
      expect(placed.at(-1)?.items.map((i) => i.words)).toEqual(["A command added once"]);
    }
  });
});
