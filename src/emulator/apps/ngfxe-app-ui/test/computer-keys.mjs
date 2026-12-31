// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `computer-keys` scene (`--die`: any phone's image, its `final.nand` beside it): the computer's keyboard on
// the running phone, every key pressed in the browser and read on the machine.
//
// - First with a key map that 0.4.9 wrote and a person changed in one line, kept in the browser over a reload: their
//   line holds, and the others are today's, so a letter that 0.4.9 gave to a plug presses nothing. A key pressed as
//   soon as the page shows the phone that starts reaches it.
// - Then with the built-in map, on a phone closed or of one position: each line of `[keys]` presses its key; the
//   digits, `*`, `#` and `+` go by the sign on a US, a German and a French keyboard; a sign that the phone lacks
//   presses nothing, and neither does a letter by itself. In a wide window a digit reaches the phone after a click
//   between two choices of the menu's panel, or between two menus' titles.
// - Where the phone has an Edit key, Shift with an arrow marks text, and with F1 and F2 it copies and inserts: Edit goes
//   down first and alone until the phone takes it for held, three arrows at once are three, and Edit is up for a digit.
// - A phone with a keyboard inside, closed until then, is opened by F8: each line of `[keys.keyboard]` presses the
//   keys it names, and so does each key that needs no line; signs go by the layout, letters of another alphabet by
//   their place; F5 and F7 press nothing and are kept from the browser; Alt with Shift and a letter is no shortcut; F6
//   leaves the phone and comes back, in a wide window and a narrow one, with no letter reaching it meanwhile, and held
//   it is one press; the command palette takes the keyboard and gives it back, and a modifier let go in it is let go.
//
// WebKit's driver is a Mac to the page, so the lines for one are pressed there, and Alt is Control with Option. It has a
// US keyboard alone, with NumLock off, and one size of window: the rest is Chrome's.
//
// The lines are read from the map's own text. What a name of several keys stands for is written down here, by what the
// phone does with them, not read from the page.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { until } from "../../../../../tools/browser/cdp.mjs";
import {
  choose,
  click,
  clickSettled,
  closeView,
  configure,
  key,
  menuAway,
  menuSection,
  openView,
  powerOn,
  runFor,
  saveConfig,
  state,
  untilMachine,
} from "./drive.mjs";

const MODEL = join(dirname(fileURLToPath(import.meta.url)), "../../../libs/app/ngfxe-app-model");
const MAP = readFileSync(join(MODEL, "keymaps/keymap.ini"), "utf8");
const EARLIER = readFileSync(join(MODEL, "tests/fixtures/keymap-0.4.9.ini"), "utf8");

/** The phone's keys that a name of several, or a name by its place, stands for. */
const STROKES = {
  "kb-home": ["kb-func", "kb-stick-left"],
  "kb-end": ["kb-func", "kb-stick-right"],
  "kb-page-up": ["kb-func", "kb-stick-up"],
  "kb-page-down": ["kb-func", "kb-stick-down"],
  "kb-delete": ["kb-lshift", "kb-backspace"],
  "kb-text-start": ["kb-ctrl", "kb-func", "kb-stick-left"],
  "kb-text-end": ["kb-ctrl", "kb-func", "kb-stick-right"],
  "kb-word-left": ["kb-ctrl", "kb-left"],
  "kb-word-right": ["kb-ctrl", "kb-right"],
  "kb-paragraph-up": ["kb-ctrl", "kb-up"],
  "kb-paragraph-down": ["kb-ctrl", "kb-down"],
  "kb-program-1": ["kb-desk"],
  "kb-program-2": ["kb-telephone"],
  "kb-program-3": ["kb-messaging"],
  "kb-program-4": ["kb-web"],
  "kb-program-5": ["kb-contacts"],
  "kb-program-6": ["kb-documents"],
  "kb-program-7": ["kb-calendar"],
  "kb-program-8": ["kb-myown"],
  "mark-up": ["edit", "up"],
  "mark-down": ["edit", "down"],
  "mark-left": ["edit", "left"],
  "mark-right": ["edit", "right"],
  copy: ["edit", "lsk"],
  paste: ["edit", "rsk"],
};
/** What the key of a line with Shift does on a phone without an Edit key: what it does without Shift. */
const WITHOUT_EDIT = {
  "mark-up": "up",
  "mark-down": "down",
  "mark-left": "left",
  "mark-right": "right",
  copy: "lsk",
  paste: "rsk",
};
/** The keys that do the work of one the phone lacks, the first it has. */
const STAND_INS = { lsk: ["select"], send: ["select"], rsk: ["clear", "back"], end: ["clear"] };
/** The names of the computer's keys in a line of the map that aren't their codes. */
const CODES = {
  Up: "ArrowUp",
  Down: "ArrowDown",
  Left: "ArrowLeft",
  Right: "ArrowRight",
  LeftBracket: "BracketLeft",
};
/** The modifier keys: their codes, names and places, and the DevTools' bits. */
const MODS = {
  Alt: { code: "AltLeft", key: "Alt", bit: 1, vk: 18, location: 1 },
  Ctrl: { code: "ControlLeft", key: "Control", bit: 2, vk: 17, location: 1 },
  Meta: { code: "MetaLeft", key: "Meta", bit: 4, vk: 91, location: 1 },
  Shift: { code: "ShiftLeft", key: "Shift", bit: 8, vk: 16, location: 1 },
  // a browser shows neither Ctrl nor Alt held with a sign that the right Alt makes
  AltGr: { code: "AltRight", key: "AltGraph", bit: 0, vk: 18, location: 2 },
};
const VK = {
  Backspace: 8,
  Tab: 9,
  Enter: 13,
  NumpadEnter: 13,
  AltRight: 18,
  Escape: 27,
  Space: 32,
  PageUp: 33,
  PageDown: 34,
  End: 35,
  Home: 36,
  ArrowLeft: 37,
  ArrowUp: 38,
  ArrowRight: 39,
  ArrowDown: 40,
  Insert: 45,
  Delete: 46,
  ContextMenu: 93,
  NumpadMultiply: 106,
  NumpadAdd: 107,
  NumpadSubtract: 109,
  NumpadDivide: 111,
  Semicolon: 186,
  Equal: 187,
  Comma: 188,
  Minus: 189,
  Period: 190,
  Slash: 191,
  BracketLeft: 219,
  Backslash: 220,
  BracketRight: 221,
  Quote: 222,
};
/** What a key types, or is called, that isn't its code. */
const TYPES = {
  Space: " ",
  AltRight: "Alt",
  NumpadEnter: "Enter",
  NumpadMultiply: "*",
  NumpadAdd: "+",
  NumpadSubtract: "-",
  NumpadDivide: "/",
};

const LETTERS = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"];
const FIGURES = [..."1234567890"];
/** What the figures type with Shift on a US keyboard, in the same order. */
const OVER_FIGURES = [..."!@#$%^&*()"];
/** Where three layouts have a telephone's signs and some that it lacks: the sign, the key and what is held with it. */
const NUMBER_SIGNS = {
  us: [
    ...FIGURES.map((d) => [d, `Digit${d}`]),
    ["*", "Shift+Digit8"],
    ["#", "Shift+Digit3"],
    ["+", "Shift+Equal"],
    ["!", "Shift+Digit1"],
    ["@", "Shift+Digit2"],
  ],
  german: [
    ...FIGURES.map((d) => [d, `Digit${d}`]),
    ["*", "Shift+BracketRight"],
    ["#", "Backslash"],
    ["+", "BracketRight"],
    ["!", "Shift+Digit1"],
    ['"', "Shift+Digit2"],
  ],
  french: [
    ...FIGURES.map((d) => [d, `Shift+Digit${d}`]),
    ["*", "Backslash"],
    ["#", "AltGr+Digit3"],
    ["+", "Shift+Equal"],
    ["%", "Shift+Quote"],
    ["@", "AltGr+Digit0"],
  ],
};
/** The signs of a French keyboard's row of figures without Shift: each is a figure by its place on a phone. */
const FRENCH_ROW = [..."&é\"'(-è_çà"];
/** Signs typed on the phone's own keyboard, by layout: the sign, the key, and the phone's keys with that sign. */
const KEYBOARD_SIGNS = {
  us: [
    ["A", "Shift+KeyA", ["kb-lshift", "kb-a"]],
    ["-", "Minus", ["kb-lshift", "kb-6"]],
    [":", "Shift+Semicolon", ["kb-lshift", "kb-semicolon"]],
    ["\\", "Backslash", ["kb-func", "kb-slash"]],
  ],
  german: [
    ["z", "KeyY", ["kb-z"]],
    ["@", "AltGr+KeyQ", ["kb-lshift", "kb-2"]],
    ["{", "AltGr+Digit7", ["kb-func", "kb-9"]],
    ["/", "Shift+Digit7", ["kb-slash"]],
  ],
  french: [
    ["a", "KeyQ", ["kb-a"]],
    ["1", "Shift+Digit1", ["kb-1"]],
    ["&", "Digit1", ["kb-lshift", "kb-7"]],
    ["é", "Digit2", ["kb-func", "kb-e"]],
  ],
  ukrainian: [
    ["ф", "KeyA", ["kb-a"]],
    ["щ", "KeyO", ["kb-o"]],
  ],
};

/** A chord (`Alt+Digit1`) as the DevTools send it: the modifiers, then the key; `sign`: what the key types. */
function chordOf(text, sign) {
  const names = text.split("+");
  const code = names.pop();
  const letter = /^Key([A-Z])$/.exec(code)?.[1];
  const digit = /^(?:Digit|Numpad)(\d)$/.exec(code)?.[1];
  const f = /^F(\d+)$/.exec(code)?.[1];
  const number = digit === undefined ? undefined : Number(digit) + (code.startsWith("Numpad") ? 96 : 48);
  return {
    mods: names.map((n) => MODS[n]),
    k: {
      code,
      key: sign ?? letter?.toLowerCase() ?? digit ?? TYPES[code] ?? code,
      windowsVirtualKeyCode: letter?.charCodeAt(0) ?? (f ? 111 + Number(f) : (number ?? VK[code] ?? 0)),
      ...(code === "AltRight" ? { location: 2 } : code.startsWith("Numpad") ? { location: 3 } : {}),
    },
  };
}

/** What the map's names of the modifiers are on a Mac: Option alone makes signs there. */
const ON_A_MAC = { Alt: "Ctrl+Alt", Option: "Alt", Command: "Meta" };

/** The lines `PC KEY = PHONE KEY` of a section of the map; those for a Mac's keys are for a Mac alone (`mac`). */
function linesOf(section, mac) {
  const [, , body] = MAP.replace(/\r/g, "").split(new RegExp(`^(\\[${section}\\])\n`, "m"));
  const lines = body
    .split(/^\[/m)[0]
    .split("\n")
    .map((l) => /^([^;=]+?) *= *(\S+)/.exec(l))
    .filter((m) => m !== null && (mac || !/^(Command|Option)\+/.test(m[1])))
    .map(([, pc, target]) => {
      const names = pc.split("+");
      const last = names.pop();
      const code = CODES[last] ?? (/^[A-Z]$/.test(last) ? `Key${last}` : /^\d$/.test(last) ? `Digit${last}` : last);
      return { chord: [...names.map((n) => (mac ? ON_A_MAC[n] : undefined) ?? n), code].join("+"), target };
    });
  if (lines.length === 0) throw new Error(`no line under [${section}] in the map`);
  return lines;
}

/** The phone's keys for a name in the map: itself, those it stands for, or the one that does its work; null: none. */
function keysOf(target, names) {
  if (names.includes(target)) return [target];
  if (STROKES[target]) return STROKES[target].every((n) => names.includes(n)) ? STROKES[target] : null;
  const other = STAND_INS[target]?.find((n) => names.includes(n));
  return other === undefined ? null : [other];
}

/** The names of the phone's keys that are down, in one order. */
const downNow = (s) => s.phone.keys_down.map((k) => s.phone.names[k]).sort();
const same = (a, b) => a.length === b.length && a.every((x, i) => x === b[i]);

export async function computerKeys({ page, importDie, steps, at, browser }) {
  // Chrome's DevTools alone press a key with a sign of another layout, or change the window's size
  const chrome = browser === "chrome";
  const { b, p, errors } = await page({ dsp: null, at, extra: chrome ? ["--window-size=1440,900"] : [] });
  const wrong = [];
  const tried = {};
  let part = "";
  // WebKit's driver calls itself a Mac's Safari
  const mac = await p.eval(`navigator.userAgent.includes("Macintosh")`);
  const alt = mac ? ON_A_MAC.Alt : "Alt";
  const say = (what, more) => wrong.push({ part, what, ...more });
  const count = () => {
    tried[part] = (tried[part] ?? 0) + 1;
  };

  const running = async () => {
    await p.eval("window.__ngfxe.resume()");
    await until(async () => ((await state(p)).phone.paused ? null : true), 20_000, "the machine running again");
  };
  const send = async ({ mods, k }, down) => {
    // another browser's driver holds what is pressed
    const bits = chrome ? mods.reduce((m, x) => m | x.bit, 0) : 0;
    const modifier = (m) => ({ code: m.code, key: m.key, windowsVirtualKeyCode: m.vk, location: m.location });
    if (down) for (const m of mods) await key(p, modifier(m), true, bits);
    const types = down && [...k.key].length === 1 && (bits & 3) === 0;
    await key(p, types ? { ...k, text: k.key } : k, down, bits);
    if (!down) for (const m of [...mods].reverse()) await key(p, modifier(m), false);
  };
  /** The page's own note of the last press of `code`. */
  const noteOf = (s, code) => s.keys.filter((l) => l.down && l.code === code).at(-1);
  /** The phone's keys that are down once `there` holds of them, looked at every 100 ms of the machine's time for `ms`
   *  of it. The core stops the machine for each look, so a page that lags behind it sees the same. */
  const downOnce = async (there, ms) => {
    let down = null;
    for (let at = 0; at < ms && (down === null || !there(down)); at += 100) down = downNow(await runFor(p, 100));
    return down;
  };
  /** The chord held until exactly `expected` of the phone's keys are down, then let go until none is. */
  const presses = async (chord, expected, sign) => {
    count();
    const want = [...expected].sort();
    const c = chordOf(chord, sign);
    await send(c, true);
    const down = await downOnce((now) => same(now, want), 3000);
    if (!same(down, want)) say(chord, { sign, expected: want, down });
    const note = (await state(p)).keys.filter((l) => l.down).at(-1);
    if (note?.code !== c.k.code || !note.prevented) say(chord, { sign, expected: "kept from the browser", note });
    await send(c, false);
    const left = await downOnce((now) => now.length === 0, 6000);
    if (left.length > 0) say(chord, { sign, expected: "let go", down: left });
    await running();
  };
  /** A chord whose keys are down on the phone for a moment only, watched 20 ms of the machine's time at a time: the
   *  phone's Chr by itself (`waits`: nothing while it is held, a tap as it is let go), and what is held with a Mac's
   *  Command key, under which no browser tells of a key's release. */
  const tapped = async (chord, expected, waits) => {
    count();
    const want = [...expected].sort();
    const c = chordOf(chord);
    await runFor(p, 20);
    await send(c, true);
    if (waits) {
      const down = downNow(await runFor(p, 150));
      if (down.length > 0) say(chord, { expected: "nothing while it is held", down });
      await send(c, false);
    }
    const seen = [];
    for (let i = 0; i < 50 && !seen.some((now) => same(now, want)); i++) seen.push(downNow(await runFor(p, 20)));
    if (!seen.some((now) => same(now, want))) {
      const down = [...new Set(seen.map((now) => now.join("+")))];
      say(chord, { expected: want, down });
    }
    const note = noteOf(await state(p), c.k.code);
    if (note?.prevented !== true) say(chord, { expected: "kept from the browser", note });
    if (!waits) await send(c, false);
    await running();
    await untilMachine(p, (s) => downNow(s).length === 0 || null, chord, { guest: 6000 }).catch(async () => {
      say(chord, { expected: "let go", down: downNow(await state(p)) });
    });
  };
  /** The chord held 150 ms of the machine's time, in which no key of the phone goes down, but for its own Shift under
   *  the computer's; the page's state then. */
  const nothing = async (chord, sign) => {
    count();
    const c = chordOf(chord, sign);
    await send(c, true);
    const s = await runFor(p, 150);
    const down = downNow(s).filter((n) => n !== "kb-lshift" || !c.mods.includes(MODS.Shift));
    if (down.length > 0) say(chord, { sign, expected: "nothing", down });
    await send(c, false);
    await running();
    return s;
  };
  /** `+` on number keys: their `*` twice, watched 20 ms of the machine's time at a time. */
  const plus = async (chord) => {
    count();
    const c = chordOf(chord, "+");
    const seen = [];
    await runFor(p, 20);
    await send(c, true);
    for (let i = 0, last = ""; i < 40; i++) {
      const now = downNow(await runFor(p, 20)).join("+");
      if (now !== last && now !== "") seen.push(now);
      last = now;
    }
    await send(c, false);
    await running();
    if (!same(seen, ["*", "*"])) say(chord, { sign: "+", expected: ["*", "*"], down: seen });
  };
  /** Shift with an arrow or a soft key on a phone whose Edit key marks text, copies and inserts: Edit goes down first
   *  and alone, until the phone takes it for held (let go under 800 ms it opens a menu), stays down for the presses
   *  after that one, which go at once, and comes up with Shift, or before a digit. */
  const marks = async () => {
    const shift = { code: "ShiftLeft", key: "Shift", windowsVirtualKeyCode: 16, location: 1 };
    let held = false;
    const edge = async (code, down, sign) => {
      if (code === "Shift") held = down;
      const k = code === "Shift" ? shift : chordOf(code, sign).k;
      await key(p, down && sign !== undefined ? { ...k, text: sign } : k, down, chrome && held ? MODS.Shift.bit : 0);
    };
    /** What is down, looked at every 20 ms of the machine's time until it is `last` (for "": again): each change, and
     *  how long it stood. */
    const seen = async (last) => {
      const all = [];
      for (let i = 0; i < 100; i++) {
        const now = downNow(await runFor(p, 20)).join("+");
        if (all.at(-1)?.[0] === now) all.at(-1)[1] += 20;
        else all.push([now, 20]);
        if (now === last && (last !== "" || all.length > 1)) break;
      }
      return all;
    };
    /** The same from the first press on: a look may come just before it. */
    const pressed = async (last) => {
      const all = await seen(last);
      return all.length > 1 && all[0][0] === "" && all[0][1] <= 40 ? all.slice(1) : all;
    };
    /** Edit goes down by itself for 800 ms at least, then key `name` with it, and at the end `last` is down. */
    const counts = async (what, name, last) => {
      count();
      const got = await pressed(last);
      const both = `edit+${name}`;
      const fine =
        got[0][0] === "edit" &&
        got[0][1] >= 800 &&
        got[1]?.[0] === both &&
        got.at(-1)[0] === last &&
        got.slice(2).every(([now]) => ["edit", "", last].includes(now));
      if (!fine) say(what, { expected: ["edit, 800 ms at least", both, last], down: got });
    };
    /** `last` is down at once, and nothing but it and `before` until then. */
    const settles = async (what, before, last) => {
      count();
      const got = await seen(last);
      const ms = got.slice(0, -1).reduce((n, [, t]) => n + t, 0);
      const fine = got.at(-1)[0] === last && ms <= 120 && got.every(([now]) => now === last || now === before);
      if (!fine) say(what, { expected: `${last || "nothing"}, at once`, down: got });
    };
    const taps = async (...edges) => {
      for (const e of edges) await edge(...e);
    };
    await runFor(p, 20);
    await taps(["Shift", true], ["ArrowLeft", true]);
    await counts("Shift, then Left", "left", "edit+left");
    await edge("ArrowLeft", false);
    await settles("Left let go", "edit+left", "edit");
    for (const [code, name] of [
      ["ArrowRight", "right"],
      ["F1", "lsk"],
      ["F2", "rsk"],
    ]) {
      await edge(code, true);
      await settles(`${code} under the same Shift`, "edit", `edit+${name}`);
      await edge(code, false);
      await settles(`${code} let go`, `edit+${name}`, "edit");
    }
    await edge("Shift", false);
    await settles("Shift let go", "edit", "");
    // all of it tapped at once: it still counts, and no menu opens
    for (const [code, name] of [
      ["ArrowLeft", "left"],
      ["F1", "lsk"],
    ]) {
      await taps(["Shift", true], [code, true], [code, false], ["Shift", false]);
      await counts(`Shift with ${code}, a tap`, name, "");
    }
    // three at once are three, none closer to the next than the phone reads them
    count();
    const left = [
      ["ArrowLeft", true],
      ["ArrowLeft", false],
    ];
    await taps(["Shift", true], ...left, ...left, ...left, ["Shift", false]);
    const three = await pressed("");
    const times = three.filter(([now]) => now === "edit+left").length;
    if (three[0][0] !== "edit" || three[0][1] < 800 || times !== 3)
      say("Shift with three Lefts, a tap", {
        expected: "edit, 800 ms at least, then edit+left three times",
        down: three,
      });
    if (chrome) {
      // a French keyboard's figure is typed with Shift: Edit is up for it
      await taps(["Shift", true], ["ArrowLeft", true], ["ArrowLeft", false], ["Digit5", true, "5"]);
      await counts("a digit right after a mark", "left", "5");
      await taps(["Digit5", false], ["Shift", false]);
      await settles("the digit let go", "5", "");
    }
    await running();
  };
  const focused = () =>
    p.eval(`(() => {
      const a = document.activeElement;
      if (a === document.body || a?.closest("[data-phone-keys]") != null) return "phone";
      return a?.tagName === "INPUT" ? "field" : "page";
    })()`);
  /** The last press of `code` ran no command of the window's and opened nothing. */
  const noCommand = (code, s) => {
    const { action } = noteOf(s, code) ?? {};
    if ((action === "-" || action === "phone") && s.dialog === null) return;
    say(code, { expected: "no command of the window's", action, dialog: s.dialog });
  };

  /** Edits the map in its open editor, by `edit`, and saves it. */
  const saved = async (edit) => {
    await until(
      () => p.eval(`(document.querySelector('textarea[name="keymap"]')?.value ?? "") !== "" || null`),
      20_000,
      "the editor with the map",
    );
    await edit();
    const verdict = () => p.eval(`document.querySelector("[data-keymap-verdict]")?.textContent ?? ""`);
    await until(async () => /^\d+ keys bound.*Not saved/.test(await verdict()) || null, 30_000, "the map checked");
    /** The editor off the page: it stays there, with the keyboard, while it moves out. */
    const gone = (ms) =>
      until(
        () => p.eval(`document.querySelector('textarea[name="keymap"]') === null || null`),
        ms,
        "the editor closed",
      );
    await clickSettled(p, '[role="dialog"] button', "Save");
    await gone(20_000).catch(async () => {
      // it stays, and says the map is saved
      await until(async () => !(await verdict()).includes("Not saved") || null, 20_000, "the map saved");
      await clickSettled(p, '[role="dialog"] button', "Close");
      await gone(10_000);
    });
  };

  /** Clicks a place of the group `selector` that none of its controls covers, which gives the group itself the keyboard
   *  in the browser. The phone has it back, for the digit that comes next. */
  const beside = async (selector) => {
    const at = await p.eval(`(() => {
      for (const group of document.querySelectorAll(${JSON.stringify(selector)})) {
        group.scrollIntoView({ block: "center" });
        const { left, top, right, bottom } = group.getBoundingClientRect();
        for (let y = top + 0.5; y < bottom; y++)
          for (let x = left + 0.5; x < right; x++) if (document.elementFromPoint(x, y) === group) return { x, y };
      }
      return null;
    })()`);
    if (at === null) throw new Error(`no place between the controls of ${selector}`);
    await p.click(at.x, at.y);
    if ((await focused()) !== "phone") say(selector, { expected: "the keyboard on the phone", now: await focused() });
    await presses("Digit5", ["5"]);
  };

  /** The phone brought into the position `pose` by the key that moves its lid. */
  const lid = async (pose) => {
    if ((await state(p)).phone.pose === pose) return;
    await nothing("F8");
    await untilMachine(p, (s) => s?.phone.pose === pose || null, `the phone ${pose}`, { guest: 5000 });
  };

  const onNumberKeys = async (names) => {
    for (const { chord, target } of linesOf("keys", mac)) {
      const keys = keysOf(target, names) ?? keysOf(WITHOUT_EDIT[target], names);
      // the headset's button is no key without a headset
      if (keys === null) await nothing(chord);
      else if (target !== "hook") await presses(chord, keys);
    }
    for (const [code, name] of [
      ["ArrowUp", "up"],
      ["ArrowDown", "down"],
      ["ArrowLeft", "left"],
      ["ArrowRight", "right"],
      ["Home", "home"],
    ])
      if (names.includes(name)) await presses(code, [name]);
    for (const code of [...LETTERS.map((l) => `Key${l}`), "Escape"]) noCommand(code, await nothing(code));
    const numbers = names.includes("5");
    const whole = part;
    for (const [layout, signs] of Object.entries(NUMBER_SIGNS)) {
      if (!chrome && layout !== "us") continue;
      part = `${whole}, ${layout}`;
      for (const [sign, chord] of signs) {
        if (!numbers || !/[0-9*#+]/.test(sign)) await nothing(chord, sign);
        else if (sign === "+") await plus(chord);
        else await presses(chord, [sign], sign);
      }
    }
    if (names.includes("edit")) {
      part = `${whole}, marks in a text`;
      await marks();
    }
    if (!numbers) return;
    part = `${whole}, french`;
    if (chrome) for (const [i, sign] of FRENCH_ROW.entries()) await presses(`Digit${FIGURES[i]}`, [FIGURES[i]], sign);
    part = `${whole}, the number block`;
    for (const d of FIGURES) await presses(`Numpad${d}`, [d]);
    // the block without NumLock: still the figures
    await presses("Numpad8", ["8"], "ArrowUp");
    await presses("Numpad7", ["7"], "Home");
    await presses("NumpadMultiply", ["*"]);
    await plus("NumpadAdd");
  };

  const onKeyboard = async (names) => {
    // the letters of a Ukrainian keyboard where the map gives a sign's key by its place
    const by = chrome ? { BracketLeft: "х", Period: "ю" } : {};
    for (const { chord, target } of linesOf("keys.keyboard", mac)) {
      const keys = keysOf(target, names);
      if (keys === null) say(chord, { expected: target, down: "no such key" });
      else if (chord === "AltRight" || chord.startsWith("Meta+")) await tapped(chord, keys, chord === "AltRight");
      else await presses(chord, keys, by[chord]);
    }
    for (const l of LETTERS) await presses(`Key${l}`, [`kb-${l.toLowerCase()}`]);
    for (const d of FIGURES) await presses(`Digit${d}`, [`kb-${d}`]);
    for (const [code, name] of [
      ["Escape", "kb-esc"],
      ["Tab", "kb-tab"],
      ["Enter", "kb-enter"],
      ["Backspace", "kb-backspace"],
      ["Space", "kb-space"],
      ["ArrowUp", "kb-up"],
      ["ArrowDown", "kb-down"],
      ["ArrowLeft", "kb-left"],
      ["ArrowRight", "kb-right"],
      ["Home", "kb-home"],
      ["End", "kb-end"],
      ["PageUp", "kb-page-up"],
      ["PageDown", "kb-page-down"],
      ["Delete", "kb-delete"],
    ])
      await presses(code, keysOf(name, names) ?? [name]);
    await presses("Ctrl+KeyC", ["kb-ctrl", "kb-c"]);
    if (mac) await tapped("Meta+KeyC", ["kb-ctrl", "kb-c"], false);
    // the number block with NumLock, and without
    if (chrome) await presses("Numpad7", ["kb-7"]);
    await presses("Numpad7", STROKES["kb-home"], "Home");
    await presses("Numpad8", ["kb-up"], "ArrowUp");
    const whole = part;
    for (const [layout, signs] of Object.entries(KEYBOARD_SIGNS)) {
      if (!chrome && layout !== "us") continue;
      part = `${whole}, ${layout}`;
      for (const [sign, chord, keys] of signs) await presses(chord, keys, sign);
    }
    part = `${whole}, the browser and the window`;
    const { session } = (await state(p)).phone;
    for (const code of ["F5", "F7"]) {
      const s = await nothing(code);
      if (noteOf(s, code)?.prevented !== true) say(code, { expected: "kept from the browser" });
      if (s.phone.session !== session) throw new Error(`${code} loaded the page again`);
    }
    for (const l of LETTERS) noCommand(`Key${l}`, await nothing(`Alt+Shift+Key${l}`, l));
    // on a Mac the two make a sign
    if (!mac)
      for (const [i, d] of FIGURES.entries())
        noCommand(`Digit${d}`, await nothing(`Shift+Alt+Digit${d}`, OVER_FIGURES[i]));
    for (const l of "CKM") await nothing(`Shift+Alt+Key${l}`, l);
    await presses(`${alt}+KeyC`, ["kb-caps"]);
    const outAndBack = async () => {
      await nothing("F6");
      if ((await focused()) !== "page") say("F6", { expected: "the keyboard on the page", now: await focused() });
      await nothing("KeyA");
      await nothing("F6");
      if ((await focused()) !== "phone")
        say("F6 again", { expected: "the keyboard on the phone", now: await focused() });
      await presses("KeyA", ["kb-a"]);
    };
    await outAndBack();
    // held, it is one press
    count();
    const f6 = chordOf("F6").k;
    await key(p, f6, true);
    for (let i = 0; i < 5; i++) {
      await key(p, { ...f6, autoRepeat: true }, true);
      if ((await focused()) !== "page") say("F6 held", { expected: "the keyboard on the page", now: await focused() });
    }
    await key(p, f6, false);
    if ((await focused()) === "page") await nothing("F6");
    if (chrome) {
      // the display large, its keys laid out under it: Shift+F6 goes to them, F6 to the bar as ever
      part = `${whole}, screen and keys`;
      const view = async (name) => {
        const menu = await openView(p);
        await clickSettled(p, `${menu} [role="menuitemradio"]`, name);
        await closeView(p);
        await p.eval("document.activeElement?.blur()");
      };
      await view("Screen and keys");
      await outAndBack();
      await nothing("Shift+F6");
      const onKey = () => p.eval(`document.activeElement?.matches("[data-phone-keys] [data-key]") === true`);
      if (!(await onKey())) say("Shift+F6", { expected: "the keyboard on a key of the phone", now: await focused() });
      await nothing("F6");
      if ((await focused()) !== "page") say("F6 from a key", { expected: "the app's bar", now: await focused() });
      await nothing("F6");
      if (await onKey()) say("F6 from the bar", { expected: "the phone, no key of it", now: "a key" });
      await presses("Tab", ["kb-tab"]);
      await nothing("Shift+F6");
      await nothing("Shift+F6");
      if (await onKey()) say("Shift+F6 again", { expected: "the phone, no key of it", now: "a key" });
      await presses("KeyA", ["kb-a"]);
      await view("Whole phone");
      part = `${whole}, the browser and the window`;
    }
    await nothing("Ctrl+KeyK");
    if ((await focused()) !== "field") say("Ctrl+K", { expected: "the command palette", now: await focused() });
    await nothing("KeyA");
    await nothing("Escape");
    await presses("KeyA", ["kb-a"]);
    if (!chrome) return;
    // a modifier let go while a text field composes an accent is let go for the phone too
    part = `${whole}, an accent composed`;
    for (const name of ["Alt", "Shift"]) {
      const { code, key: called, vk, bit, location } = MODS[name];
      const modifier = { code, key: called, windowsVirtualKeyCode: vk, location };
      await nothing("Ctrl+KeyK");
      await key(p, modifier, true, bit);
      await p.send("Input.imeSetComposition", { text: "´", selectionStart: 1, selectionEnd: 1 });
      await key(p, modifier, false);
      await p.send("Input.insertText", { text: "é" });
      await nothing("Escape");
      if ((await focused()) !== "phone") say(name, { expected: "the palette closed", now: await focused() });
      await presses("KeyC", ["kb-c"]);
      await presses("F1", ["cba1"]);
      // pressed once more, a modifier that stayed is let go
      await key(p, modifier, true, bit);
      await key(p, modifier, false);
      await runFor(p, 100);
      await running();
    }
    // a narrow window has its one bar at its foot
    part = `${whole}, a narrow window`;
    await p.send("Emulation.setDeviceMetricsOverride", {
      width: 430,
      height: 900,
      deviceScaleFactor: 1,
      mobile: false,
    });
    await until(() => p.eval(`document.querySelector('[data-shell="phone"]') !== null || null`), 10_000, "its layout");
    await outAndBack();
    part = `${whole}, a narrow window, its bar hidden`;
    await click(p, "[data-bar-toggle]", "");
    await p.eval("document.activeElement?.blur()");
    await outAndBack();
  };

  /** The next phone's 5 is pressed right behind the page's word to the core that it starts, before the core has said
   *  anything of it, and let go once it is down on the phone. */
  const pressAtStart = () =>
    p.eval(`(() => {
      const five = (type) =>
        document.body.dispatchEvent(
          new KeyboardEvent(type, { code: "Digit5", key: "5", bubbles: true, cancelable: true }),
        );
      const early = { pressed: null, taken: false };
      const { postMessage } = Worker.prototype;
      Worker.prototype.postMessage = function (...sent) {
        postMessage.apply(this, sent);
        if (sent[0]?.command?.type !== "open") return;
        Worker.prototype.postMessage = postMessage;
        queueMicrotask(() => {
          early.pressed = window.__ngfxe.state().phone.state;
          five("keydown");
          const look = setInterval(() => {
            const { phone } = window.__ngfxe.state();
            if (!phone.open || !phone.keys_down.some((k) => phone.names[k] === "5")) return;
            early.taken = true;
            early.end();
          }, 2);
          early.end = () => {
            clearInterval(look);
            five("keyup");
          };
        });
      };
      window.__early = early;
    })()`);
  /** Whether the phone took it. */
  const taken = async () => {
    count();
    const { pressed, taken } = await p.eval("({ pressed: __early.pressed, taken: __early.taken })");
    if (!taken) await p.eval("__early.end?.()");
    if (pressed !== "opening" || !taken) say("Digit5 as the phone starts", { expected: "5", pressed, taken });
  };

  try {
    part = "a map of 0.4.9";
    const own = EARLIER.replace(/^F3 = send.*$/m, "G = send");
    if (own === EARLIER) throw new Error("no line F3 = send in 0.4.9's map");
    await click(p, "button", "Edit keyboard map…");
    await saved(async () => {
      await clickSettled(p, 'textarea[name="keymap"]', "");
      await p.eval(`document.querySelector('textarea[name="keymap"]').select()`);
      await p.send("Input.insertText", { text: own });
    });
    await p.reload();
    await until(async () => (await state(p).catch(() => null))?.phase === "ready" || null, 60_000, "the page again");
    await importDie(p);
    // a key may open the phone's camera: with its own there is no question of the browser's, for which the page lets go
    // of every key
    await configure(p);
    for (const [name, own] of [
      ["camera", "pattern"],
      ["mic", "builtin"],
    ])
      if (await p.eval(`document.querySelector('select[name="${name}"]') !== null`)) await choose(p, name, own);
    await saveConfig(p);
    await pressAtStart();
    await powerOn(p, steps);
    await taken();
    const { names } = (await state(p)).phone;
    if (names.includes("kb-a")) await lid("closed");
    await presses("KeyG", keysOf("send", names));
    await nothing("F3");
    for (const l of LETTERS) if (l !== "G") noCommand(`Key${l}`, await nothing(`Key${l}`));
    if (names.includes("menu")) await presses(`${alt}+KeyM`, ["menu"]);

    // the built-in map again, in the running phone's own menu
    part = "the built-in map";
    await menuSection(p, "keyboard");
    await clickSettled(p, '[data-section-body="keyboard"] button', "Edit…");
    await saved(() => clickSettled(p, '[role="dialog"] button', "Built-in map"));
    await menuAway(p);
    // the window gone, the phone itself has the keyboard, not only the page's body
    const onPhone = () => p.eval(`document.activeElement?.closest("[data-phone-keys]") != null || null`);
    await until(onPhone, 2_000, "the keyboard back").catch(async () => {
      const now = await p.eval(`document.activeElement?.tagName ?? "nothing"`);
      say("Close", { expected: "the keyboard on the phone", now });
    });
    await p.eval("document.activeElement?.blur()");
    if (chrome) {
      await menuSection(p, "actions");
      await beside('[data-section-body="actions"] [role="radiogroup"]');
      await beside('[role="menubar"]');
    }
    await nothing("KeyG");
    await onNumberKeys(names);
    if (names.includes("kb-a")) {
      part = "open";
      await lid("open");
      await onKeyboard(names);
    }
  } catch (e) {
    const { phone, dialog, notice, keys } = (await state(p).catch(() => null)) ?? {};
    const now = {
      paused: phone?.paused,
      open: phone?.open,
      guest_ms: phone?.guest_ms,
      dialog,
      notice,
      keys: keys?.slice(-6),
    };
    return { ok: false, tried, wrong, errors, fell: { part, why: String(e.stack ?? e), now } };
  } finally {
    await b.close();
  }
  return { ok: wrong.length === 0 && errors.length === 0, tried, wrong, errors };
}
