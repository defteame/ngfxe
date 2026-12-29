// SPDX-License-Identifier: MPL-2.0
// The computer's keys in words, as a PC and as a Mac write them; the key map at a glance: a line per phone key in
// families, a PC key as a cap, the arrows and the digits as runs; and the Keyboard section on the demo core.

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { WEB_DEFAULT_KEYS } from "@ngfxe/core";
import { boundOn, EVERY_KEY_FACE } from "@ngfxe/core/key-faces";
import { keymapInfo } from "../../core/bindings";
import { type Harness } from "../../test/harness";
import { bestCap, capOf, keyTip, keySummary, menusHave, shortcutCap } from "./keycaps";
import { runningPhone } from "../../test/app";

afterEach(() => {
  vi.unstubAllGlobals();
});

/** The built-in map's bindings, for a phone of the usual keys (`ngfxe-app-model`'s `keymaps/keymap.ini`, the web's changes taken). */
const BUILT_IN: Record<string, string[]> = {
  ...Object.fromEntries(["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"].map((d) => [d, [d, `Numpad${d}`]])),
  "*": ["S", "NumpadMultiply"],
  "#": ["H", "NumpadDivide"],
  up: ["Up"],
  down: ["Down"],
  left: ["Left"],
  right: ["Right"],
  lsk: ["Enter", "NumpadEnter", "F1"],
  rsk: ["Backspace", "F2"],
  send: ["F3", "NumpadAdd"],
  end: ["F4", "NumpadSubtract"],
  volup: ["PageUp"],
  voldown: ["PageDown"],
  power: ["P"],
  charger: ["C"],
  headset: ["J"],
  hook: ["K"],
  simout: ["I"],
};
const KEYS = [
  ...["1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#"],
  ...["lsk", "rsk", "up", "down", "left", "right", "send", "end", "volup", "voldown", "power"],
  ...["hook", "charger", "headset", "simout"],
];

const texts = (row: ReturnType<typeof keySummary>[number]) => row.items.map((i) => i.caps.map((c) => c.text));

describe("a PC key as a cap", () => {
  it("is what a keyboard writes on it: the arrows as glyphs, its own legends, the numeric keypad's keys by Num", () => {
    const cap = (n: string) => capOf(n).text;
    expect(["Up", "Down", "Left", "Right"].map(cap)).toEqual(["↑", "↓", "←", "→"]);
    expect(["Enter", "Backspace", "Space", "Tab", "F12", "A", "7"].map(cap)).toEqual([
      "Enter",
      "Backspace",
      "Space",
      "Tab",
      "F12",
      "A",
      "7",
    ]);
    expect(["Escape", "PageUp", "PageDown", "Insert", "Delete"].map(cap)).toEqual([
      "Esc",
      "PgUp",
      "PgDn",
      "Ins",
      "Del",
    ]);
    expect(
      ["Numpad5", "NumpadAdd", "NumpadSubtract", "NumpadMultiply", "NumpadDivide", "NumpadEnter"].map(cap),
    ).toEqual(["Num 5", "Num +", "Num −", "Num *", "Num /", "Num Enter"]);
    expect(["Minus", "Equals", "Comma", "Slash", "Backquote"].map(cap)).toEqual(["-", "=", ",", "/", "`"]);
    expect(["AltRight", "ControlLeft", "ShiftRight", "ContextMenu"].map(cap)).toEqual([
      ...["Right Alt", "Ctrl", "Right Shift", "Menu"],
    ]);
    // those held with it before it, each a cap of its own
    expect(capOf("Ctrl+Alt+5")).toEqual({ parts: ["Ctrl", "Alt", "5"], text: "Ctrl Alt 5", name: "Ctrl+Alt+5" });
    expect(capOf("Shift+Up").text).toBe("Shift ↑");
    expect(capOf("NumpadMultiply").name).toBe("NumpadMultiply");
  });

  it("is what a Mac writes there: its signs in its order, Alt as Control with Option, the F keys with fn", () => {
    const cap = (n: string) => capOf(n, true).text;
    expect(["Alt+1", "Alt+Up", "Ctrl+C", "Shift+Alt+M"].map(cap)).toEqual(["⌃⌥1", "⌃⌥↑", "⌃C", "⌃⌥⇧M"]);
    expect(["Command+C", "Option+Left"].map(cap)).toEqual(["⌘C", "⌥←"]);
    expect(["F1", "Shift+F1", "AltRight", "AltLeft", "Enter", "Home"].map(cap)).toEqual([
      ...["fn F1", "⇧ fn F1", "Right Option", "Option", "Return", "fn ←"],
    ]);
    expect(capOf("Alt+1", true).parts).toEqual(["⌃", "⌥", "1"]);
    expect(capOf("F1", true).parts).toEqual(["fn", "F1"]);
    // a shortcut of the window's is Command's
    expect(["Ctrl+S", "Ctrl+Shift+L", "Alt+Shift+T"].map((n) => shortcutCap(n, true).text)).toEqual([
      ...["⌘S", "⇧⌘L", "⌥⇧T"],
    ]);
    expect(shortcutCap("Ctrl+S", false).text).toBe("Ctrl S");
  });

  it("is none for a key that this computer has not: Command and Option are a Mac's, the menu key a PC's", () => {
    const bound = ["ContextMenu", "Command+Left", "Option+Left", "Alt+Shift+M"];
    expect(bestCap(bound, false)?.text).toBe("Menu");
    expect(bestCap(bound, true)?.text).toBe("⌘←");
    expect(bestCap(["Command+C"], false)).toBeUndefined();
  });
});

describe("a key's tip", () => {
  it("is its name in the lists and the PC keys that press it", () => {
    expect(keyTip("kb-desk", ["Alt+1"])).toBe("Desk · Alt 1");
    expect(keyTip("kb-func", ["AltRight"])).toBe("Chr · Right Alt");
    expect(keyTip("volup", ["PageUp"])).toBe("Volume up · PgUp");
    expect(keyTip("power", ["P", "F12"])).toBe("Power · P, F12");
    expect(keyTip("voldown", [])).toBe("Volume down");
    expect(keyTip("ptt", ["Alt+T"], { names: ["ptt"], titles: ["Talk key"] })).toBe("Talk key · Alt T");
    // star and hash by their signs too, whatever key types them
    expect(keyTip("*", ["NumpadMultiply"])).toBe("Star · *, Num *");
  });
});

describe("the lines", () => {
  const lines = keySummary(KEYS, BUILT_IN);
  const line = (id: string) => {
    const r = lines.find((x) => x.id === id);
    if (!r) throw new Error(`no line ${id}`);
    return r;
  };

  it("are a line per phone key a person looks for, in families, only for keys the phone has", () => {
    expect(lines.map((r) => r.label)).toEqual([
      "Navigate",
      "Left soft key",
      "Right soft key",
      "Call",
      "End",
      "Digits",
      "Star",
      "Hash",
      "Power",
      "Volume up",
      "Volume down",
      "Charger",
      "Headset",
      "Headset button",
      "SIM card",
    ]);
    // a family's first line after another starts with a hairline
    expect(lines.filter((r) => r.split).map((r) => r.id)).toEqual(["lsk", "send", "digits", "power", "charger"]);
    // a phone with no side keys and no accessories has neither family
    const few = keySummary(["1", "2", "lsk", "send"], BUILT_IN);
    expect(few.map((r) => [r.label, r.split])).toEqual([
      ["Left soft key", false],
      ["Call", true],
      ["Digits", true],
    ]);
  });

  it("show the arrows on one line, each its arm's cap", () => {
    expect(texts(line("navigate"))).toEqual([["↑"], ["↓"], ["←"], ["→"]]);
    expect(line("navigate").items.map((i) => i.keys)).toEqual([["up"], ["down"], ["left"], ["right"]]);
    // another map's keys need saying which arm they press: a line each
    const wasd = keySummary(KEYS, { ...BUILT_IN, up: ["W"], down: ["S"], left: ["A"], right: ["D", "Right"] });
    expect(wasd.slice(0, 4).map((l) => [l.label, ...texts(l).flat()])).toEqual([
      ["Navigate up", "W"],
      ["Navigate down", "S"],
      ["Navigate left", "A"],
      ["Navigate right", "D", "→"],
    ]);
  });

  it("show every binding as a cap", () => {
    expect(texts(line("lsk"))).toEqual([["Enter", "Num Enter", "F1"]]);
    expect(line("lsk").items[0]?.title).toBe("Left soft key: Enter, Num Enter, F1");
    const many = keySummary(KEYS, { ...BUILT_IN, lsk: ["Enter", "NumpadEnter", "F1", "Space", "Tab"] });
    expect(many.find((r) => r.id === "lsk")?.items[0]?.caps.map((c) => c.text)).toEqual([
      "Enter",
      "Num Enter",
      "F1",
      "Space",
      "Tab",
    ]);
    expect(texts(line("send"))).toEqual([["F3", "Num +"]]);
    expect(texts(line("end"))).toEqual([["F4", "Num −"]]);
    expect(texts(line("*"))).toEqual([["*", "S", "Num *"]]);
    expect(texts(line("#"))).toEqual([["#", "H", "Num /"]]);
    expect(texts(line("power"))).toEqual([["P"]]);
    expect(texts(line("volup"))).toEqual([["PgUp"]]);
    expect(texts(line("hook"))).toEqual([["K"]]);
  });

  it("show the digits as runs: the top row's and the numeric keypad's", () => {
    const digits = line("digits");
    expect(digits.items.map((i) => [i.range, i.caps.map((c) => c.text)])).toEqual([
      [true, ["0", "9"]],
      [true, ["Num 0", "Num 9"]],
    ]);
    // each stands for every digit: any of them down shows it pressed
    expect(digits.items[0]?.keys).toEqual(["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]);
    expect(digits.items[0]?.title).toBe("Keys 0 to 9: 0–9, Num 0–Num 9");
    // a binding outside the runs, or no run whole (a digit unbound): a line each, every binding a cap
    const more = keySummary(KEYS, { ...BUILT_IN, "5": ["5", "Numpad5", "Space"] });
    expect(more.find((r) => r.id === "digits")).toBeUndefined();
    expect(more.find((r) => r.id === "5")).toMatchObject({ label: "Key 5", split: false });
    expect(texts(more.find((r) => r.id === "5") ?? line("digits"))).toEqual([["5", "Num 5", "Space"]]);
    const each = keySummary(KEYS, { ...BUILT_IN, "7": [] });
    expect(each.filter((r) => /^Key \d$/.test(r.label))).toHaveLength(10);
    expect(each.find((r) => r.id === "7")?.items[0]).toMatchObject({ caps: [], title: "Key 7: no keyboard key" });
  });

  it("show a keyboard's letters, its digits, its arrows and the buttons beside its display on a line each", () => {
    const signs = Array.from("ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789");
    const names = [
      ...["cba1", "cba2", "cba3", "cba4", "kb-desk", "kb-esc", "kb-equals"],
      ...signs.map((c) => `kb-${c.toLowerCase()}`),
      ...["kb-enter", "kb-up", "kb-space", "kb-left", "kb-down", "kb-right"],
    ];
    const typed: Record<string, string[]> = {
      ...Object.fromEntries(signs.map((c) => [`kb-${c.toLowerCase()}`, /\d/.test(c) ? [c, `Numpad${c}`] : [c]])),
      ...{ cba1: ["F1"], cba2: ["F2"], cba3: ["F3"], cba4: ["F4"], "kb-desk": ["Alt+1"], "kb-esc": ["Backquote"] },
      ...{ "kb-equals": ["Equals"], "kb-enter": ["Enter", "NumpadEnter"], "kb-space": ["Space"] },
      ...{ "kb-up": ["Up"], "kb-down": ["Down"], "kb-left": ["Left"], "kb-right": ["Right"] },
    };
    const seen = keySummary(names, typed);
    expect(seen.map((l) => [l.label, ...texts(l).flat()])).toEqual([
      ["Command buttons", "F1", "F4"],
      ["Desk", "Alt 1"],
      ["Esc", "`"],
      ["Keyboard digits", "0", "9", "Num 0", "Num 9"],
      ["Equals", "="],
      ["Letters", "A", "Z"],
      ["Enter", "Enter", "Num Enter"],
      ["Arrow keys", "↑", "↓", "←", "→"],
      ["Space", "Space"],
    ]);
    const letters = seen.find((l) => l.id === "kb-letters")?.items[0];
    expect(letters).toMatchObject({ range: true, title: "Keys A to Z: A–Z" });
    expect(letters?.keys).toHaveLength(26);
    // a letter with a key of its own beside its sign's: a line each
    const more = keySummary(names, { ...typed, "kb-q": ["Q", "Tab"] });
    expect(more.filter((l) => /^Key [A-Z]$/.test(l.label))).toHaveLength(26);
  });

  it("go in the order of the keys reached now, an open phone's keyboard before the keys on its lid", () => {
    const names = [...KEYS, "kb-esc", "kb-q", "kb-w", "kb-space"];
    const typed = { ...BUILT_IN, "kb-esc": ["Backquote"], "kb-q": ["Q"], "kb-w": ["W"], "kb-space": ["Space"] };
    const lid = keySummary(names, typed, undefined, (k) => !k.startsWith("kb-"));
    const open = keySummary(names, typed, undefined, (k) => k.startsWith("kb-"));
    const boards = (lines: typeof lid) =>
      lines.map((l) => l.items.some((i) => i.keys.some((k) => k.startsWith("kb-"))));
    // the same lines, each family whole and split from the one before it
    expect(open.map((l) => l.id).sort()).toEqual(lid.map((l) => l.id).sort());
    expect(boards(open)).toEqual([...boards(open)].sort((a, b) => Number(b) - Number(a)));
    expect(boards(lid)).toEqual([...boards(lid)].sort((a, b) => Number(a) - Number(b)));
    expect(open[0]?.split).toBe(false);
    // unasked, as they were
    expect(keySummary(names, typed)).toEqual(keySummary(names, typed, undefined, () => true));
  });

  it("have the program keys on one line, and a stick worked with the arrows and a key held", () => {
    const programs = ["desk", "telephone", "messaging", "web", "contacts", "documents", "calendar", "myown"];
    const stick = { "kb-stick-up": "Up", "kb-stick-down": "Down", "kb-stick-left": "Left", "kb-stick-right": "Right" };
    const names = [...programs.map((p) => `kb-${p}`), "kb-stick", ...Object.keys(stick)];
    const map: Record<string, string[]> = {
      ...Object.fromEntries(programs.map((p, i) => [`kb-${p}`, [`Alt+${String(i + 1)}`]])),
      "kb-stick": ["Alt+Enter"],
      ...Object.fromEntries(Object.entries(stick).map(([k, arrow]) => [k, [`Alt+${arrow}`]])),
    };
    const seen = (bound: typeof map) => keySummary(names, bound).map((l) => [l.label, ...texts(l).flat()]);
    expect(seen(map)).toEqual([
      ["Desk to My own", "Alt 1", "Alt 8"],
      ["Joystick", "Alt ↑", "Alt ↓", "Alt ←", "Alt →"],
      ["Joystick, pressed", "Alt Enter"],
    ]);
    // one of them held otherwise: a line each
    expect(seen({ ...map, "kb-stick-up": ["Ctrl+Up"] }).map(([label]) => label)).toEqual([
      ...["Desk to My own", "Joystick, pressed", "Joystick: up", "Joystick: right", "Joystick: down", "Joystick: left"],
    ]);
  });

  it("have what a phone does with several keys and a computer with one, or with its Ctrl", () => {
    const communicator = EVERY_KEY_FACE.find((f) => f.strokes?.some((stroke) => stroke.name === "kb-home"));
    if (communicator === undefined) throw new Error("no phone with a keyboard");
    const does = (map: Record<string, string[]>) =>
      keySummary(communicator.names, map, communicator)
        .filter((l) => !l.items.some((i) => i.keys.some((k) => communicator.names.includes(k))))
        .map((l) => [l.label, ...texts(l).flat()]);
    const { bindings } = keymapInfo(boundOn(WEB_DEFAULT_KEYS, communicator), null);
    expect(does(bindings)).toEqual([
      ["Start and end of the line", "Home", "End"],
      ["Start and end of the text", "Ctrl Home", "Ctrl End"],
      ["A page up and down", "PgUp", "PgDn"],
      ["A word left and right", "Ctrl ←", "Ctrl →"],
      ["A paragraph up and down", "Ctrl ↑", "Ctrl ↓"],
      ["Delete to the right", "Del"],
      ["Zoom in and out", "Ctrl +", "Ctrl -"],
    ]);
    // a map that gives the phone's Ctrl another key: none with the computer's
    expect(does({ ...bindings, "kb-ctrl": ["CapsLock"], "kb-end": [] })).toEqual([
      ["A page up and down", "PgUp", "PgDn"],
      ["Delete to the right", "Del"],
    ]);
    // a Mac's own lines of the built-in map, which only a Mac reads
    const macs: Record<string, string> = {
      "kb-home": "Command+Left",
      "kb-end": "Command+Right",
      "kb-text-start": "Command+Up",
      "kb-text-end": "Command+Down",
      "kb-word-left": "Option+Left",
      "kb-word-right": "Option+Right",
      "kb-paragraph-up": "Option+Up",
      "kb-paragraph-down": "Option+Down",
    };
    const onAMac = Object.fromEntries(
      [...new Set([...Object.keys(bindings), ...Object.keys(macs)])].map((name) => {
        const own = macs[name];
        return [name, [...(bindings[name] ?? []), ...(own === undefined ? [] : [own])]];
      }),
    );
    vi.stubGlobal("navigator", { platform: "MacIntel", userAgent: "" });
    expect(does(onAMac)).toEqual([
      ["Start and end of the line", "⌘←", "⌘→"],
      ["Start and end of the text", "⌘↑", "⌘↓"],
      ["A page up and down", "fn ↑", "fn ↓"],
      ["A word left and right", "⌥←", "⌥→"],
      ["A paragraph up and down", "⌥↑", "⌥↓"],
      ["Delete to the right", "fn Delete"],
      ["Zoom in and out", "⌘+", "⌘-"],
    ]);
  });

  it("leave a key that the menus have to them while no key presses it", () => {
    const names = ["power", "charger", "hook", "simout"];
    const map = { hook: ["Alt+K"], charger: ["C"] };
    expect(keySummary(names, map).map((l) => l.label)).toEqual(["Charger", "Headset button"]);
    expect(menusHave({ names }, map)).toEqual(["Power", "SIM card"]);
  });

  it("put a key the families do not know last, a line each, and say when no PC key presses a key", () => {
    const more = keySummary([...KEYS, "camera", "slide"], { ...BUILT_IN, camera: ["F9"] });
    expect(more.slice(-2).map((l) => [l.label, l.split, ...texts(l).flat(), l.items[0]?.title])).toEqual([
      ["camera", true, "F9", "camera: F9"],
      ["slide", false, "slide: no keyboard key"],
    ]);
  });

  it("have the keys over the digits before them, and the push-to-talk key with the edges' keys", () => {
    const more = keySummary([...KEYS, "ptt", "clear", "menu", "edit", "select"], {
      ...BUILT_IN,
      select: ["Space"],
      edit: ["E"],
      menu: ["M"],
      clear: ["Delete"],
      ptt: ["T"],
    });
    expect(more.map((l) => [l.label, l.split, ...texts(l).flat()]).slice(1, 9)).toEqual([
      ["Select", false, "Space"],
      ["Left soft key", true, "Enter", "Num Enter", "F1"],
      ["Right soft key", false, "Backspace", "F2"],
      ["Call", true, "F3", "Num +"],
      ["End", false, "F4", "Num −"],
      ["Edit", true, "E"],
      ["Menu", false, "M"],
      ["Clear", false, "Del"],
    ]);
    expect(more.slice(9).map((l) => l.label)).toEqual([
      "Digits",
      "Star",
      "Hash",
      "Power",
      "Volume up",
      "Volume down",
      "Push-to-talk",
      "Charger",
      "Headset",
      "Headset button",
      "SIM card",
    ]);
  });

  it("call a key as its phone's guide does where that has words of its own", () => {
    const names = ["select", "1"];
    const face = { names, titles: ["Navi key", null] };
    const titles = (f?: typeof face) =>
      keySummary(names, { select: ["Enter"], "1": ["1"] }, f).map((l) => l.items[0]?.title);
    expect(titles()).toEqual(["Middle selection key: Enter", "Key 1: 1"]);
    expect(titles(face)).toEqual(["Navi key: Enter", "Key 1: 1"]);
  });
});

async function phone(): Promise<Harness> {
  const h = await runningPhone("dies/ab12-0100/r3/final.nor");
  act(() => {
    h.store.getState().setMenu(true, "keyboard");
  });
  return h;
}

describe("the Keyboard section", () => {
  it("lists the phone's keys under their head's Edit… and Reload, then the window's shortcuts, in one grid", async () => {
    await phone();
    const section = await screen.findByRole("region", { name: "Keyboard" });
    const glance = within(section).getByRole("region", { name: "Phone keys" });
    expect(
      within(glance)
        .getAllByRole("term")
        .map((t) => t.textContent),
    ).toEqual([
      "Navigate",
      "Left soft key",
      "Right soft key",
      "Call",
      "End",
      "Digits",
      "Star",
      "Hash",
      "Volume up",
      "Volume down",
      "Headset button",
    ]);
    // the rest are the menus'
    expect(glance.querySelector("[data-menus-have]")).toHaveTextContent(
      /^In the menus: Power, Charger, Headset, SIM card$/,
    );
    // a cap is a <kbd>; the arrows are glyphs; the keypad's keys say Num; an alternate is joined by "or"
    const group = (name: string) => within(glance).getByRole("group", { name });
    const caps = (name: string) => [...group(name).querySelectorAll("kbd")].map((k) => k.textContent);
    expect(caps("Navigation key: up: ↑")).toEqual(["↑"]);
    expect(caps("Left soft key: Enter, Num Enter, F1")).toEqual(["Enter", "Num Enter", "F1"]);
    expect(group("Left soft key: Enter, Num Enter, F1").textContent).toBe("EnterorNum EnterorF1");
    expect(caps("Call key: F3")).toEqual(["F3"]);
    expect(caps("Volume up: PgUp")).toEqual(["PgUp"]);
    // the keys held with one are caps of their own, read out and copied apart
    expect(caps("Headset button: Alt K")).toEqual(["Alt", "K"]);
    expect(group("Headset button: Alt K").textContent).toBe("Alt K");
    const runs = within(glance).getAllByRole("group", { name: /^Keys 0 to 9/ });
    expect(runs.map((r) => r.textContent)).toEqual(["0–9", "orNum 0–Num 9"]);
    // the head's actions; how many keys first, then where the map is kept
    expect(within(glance).getByRole("button", { name: /Edit…/ })).toBeInTheDocument();
    expect(within(glance).getByRole("button", { name: /Reload/ })).toBeInTheDocument();
    expect(glance.querySelector("[data-map-path]")).toHaveTextContent(/^\d+ keys\s·\skeymap\.ini/);
    // the window's shortcuts: the same grid, so both lists' caps start at one x
    const window = within(section).getByRole("region", { name: "Window shortcuts" });
    expect(window.closest("[data-keyboard-lists]")).toBe(glance.closest("[data-keyboard-lists]"));
    expect(within(window).getAllByRole("term").length).toBeGreaterThan(0);
    // read only: nothing in the lists is a control
    expect(glance.querySelector("dl button, dl input")).toBeNull();
  });

  it("leaves out what the phone's keyboard takes of the window's shortcuts, and says where they are", async () => {
    const h = await runningPhone("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
    act(() => {
      h.store.getState().setPose(1);
      h.store.getState().setMenu(true, "keyboard");
    });
    const section = await screen.findByRole("region", { name: "Window shortcuts" });
    const lines = () =>
      [...section.querySelectorAll('[data-slot="key-value"]')].map((l) => [
        l.querySelector("dt")?.textContent,
        ...[...l.querySelectorAll("[data-cap]")].map((c) => c.textContent),
      ]);
    const taken = "The phone's keyboard takes Ctrl and the letters now.";
    // open, with its keyboard: the page's own keys alone
    expect(lines()).toEqual([
      ["Commands", "Ctrl K"],
      ["Out of the phone and back", "F6"],
      ["Close lid", "F8"],
    ]);
    expect(section).toHaveTextContent(`${taken} The window's commands are in its menus and under Ctrl K.`);
    expect(section).toHaveTextContent("In a tab the browser keeps Ctrl N, Ctrl T and Ctrl W for itself.");
    act(() => {
      h.store.getState().setPose(0);
    });
    await waitFor(() => {
      expect(lines()).toContainEqual(["Save a snapshot", "Ctrl S"]);
    });
    expect(lines().slice(-2)).toEqual([
      ["Commands", "Ctrl K"],
      ["Open lid", "F8"],
    ]);
    expect(section).not.toHaveTextContent(taken);
    expect(section).not.toHaveTextContent("the browser keeps");
  });

  it("shows a key's caps pressed while the phone's key is down: held on the keyboard, or pressed on the phone", async () => {
    const h = await phone();
    const glance = await screen.findByRole("region", { name: "Phone keys" });
    const left = within(glance).getByRole("group", { name: /^Left soft key/ });
    const right = within(glance).getByRole("group", { name: /^Right soft key/ });
    const down = (g: HTMLElement) => [...g.querySelectorAll("kbd")].map((k) => k.hasAttribute("data-down"));
    expect(down(left)).toEqual([false, false, false]);
    // the keyboard: the stage has it, Enter is the left soft key's
    const stage = screen.getByRole("application", { name: /the phone/i });
    act(() => {
      stage.focus();
    });
    fireEvent.keyDown(stage, { code: "Enter" });
    await waitFor(() => {
      expect(down(left)).toEqual([true, true, true]);
    });
    expect(left).toHaveAttribute("data-down");
    expect(down(right)).toEqual([false, false]);
    fireEvent.keyUp(stage, { code: "Enter" });
    await waitFor(() => {
      expect(down(left)).toEqual([false, false, false]);
    });
    // the pointer on the phone's own key: at once
    const five = screen.getByRole("button", { name: "5 jkl, Key 5" });
    fireEvent.pointerDown(five, { button: 0, pointerId: 4 });
    const runs = within(glance).getAllByRole("group", { name: /^Keys 0 to 9/ });
    await waitFor(() => {
      expect(runs.map((r) => r.hasAttribute("data-down"))).toEqual([true, true]);
    });
    fireEvent.pointerUp(five, { button: 0, pointerId: 4 });
    await waitFor(() => {
      expect(runs.map((r) => r.hasAttribute("data-down"))).toEqual([false, false]);
    });
    expect(h.store.getState().phone?.state).toBe("running");
  });

  it("shows a change of the map at once, and a map's error as one line", async () => {
    const h = await phone();
    const glance = await screen.findByRole("region", { name: "Phone keys" });
    expect(within(glance).getByRole("group", { name: "Volume up: PgUp" })).toBeInTheDocument();
    expect(glance.querySelector("[data-map-note]")).toBeNull();
    // a map read with volume up on Q too, and the right soft key on two keys more: the summary is the store's key
    // map's (the demo core reads no map of its own, so the map read is set as a core reports it)
    act(() => {
      const map = h.store.getState().keymap;
      if (!map) throw new Error("no key map");
      const bindings = { ...map.bindings };
      bindings.volup = [...(bindings.volup ?? []), "Q"];
      bindings.rsk = [...(bindings.rsk ?? []), "F6", "F7"];
      h.store.setState({ keymap: { ...map, bindings } });
    });
    expect(
      [...within(glance).getByRole("group", { name: "Volume up: PgUp, Q" }).querySelectorAll("kbd")].map(
        (k) => k.textContent,
      ),
    ).toEqual(["PgUp", "Q"]);
    const right = within(glance).getByRole("group", { name: "Right soft key: Backspace, F2, F6, F7" });
    expect([...right.querySelectorAll("kbd")].map((k) => k.textContent)).toEqual(["Backspace", "F2", "F6", "F7"]);
    // a map with an error is not used: the summary shows the keys the core says are in use (the demo core's, its
    // built-in ones) and says so in one line
    await act(async () => {
      await h.store.getState().saveKeymap("[keys]\nQ = nokey\n");
    });
    const note = glance.querySelector("[data-map-note]");
    expect(note).toHaveAttribute("role", "alert");
    expect(note).toHaveTextContent(/^Map errors, previous map in use: .*'nokey' is not a key of this phone/);
    expect(within(glance).getByRole("group", { name: "Volume up: PgUp" })).toBeInTheDocument();
  });
});
