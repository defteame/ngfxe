// SPDX-License-Identifier: MPL-2.0
// @vitest-environment happy-dom
// The page in a desktop window (../src/desktop.ts): in the shells' web view the browser's keys and the web view's own
// menu are suppressed except where they are wanted, and the page's theme goes to the shell at the start and at each
// change; in a browser nothing is installed.

import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, test } from "vitest";

import { installDesktop, isBrowserKey, isMenuBarKey, menuWanted, pageTheme, type KeyLike } from "../src/desktop.ts";

afterEach(() => {
  clearMocks();
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  document.documentElement.removeAttribute("data-mode");
  document.body.replaceChildren();
  window.getSelection()?.removeAllRanges();
});

/** A key pressed on the page (or let go, `type` "keyup"): whether the page cancelled it. */
function press(init: KeyboardEventInit, on: Element = document.body, type = "keydown"): boolean {
  const e = new KeyboardEvent(type, { bubbles: true, cancelable: true, ...init });
  on.dispatchEvent(e);
  return e.defaultPrevented;
}

/** The right button's menu asked for on `el`: whether the page cancelled it. */
function menu(el: Element): boolean {
  const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2 });
  el.dispatchEvent(e);
  return e.defaultPrevented;
}

/** The page in the shell's web view: the theme's reports gathered. */
function inShell(): { told: unknown[]; off: () => void } {
  mockIPC(() => null);
  const told: unknown[] = [];
  const off = installDesktop({
    invoke: (command, args) => {
      told.push({ command, ...args });
      return Promise.resolve(null);
    },
  });
  return { told, off };
}

const tick = () => new Promise<void>((ok) => setTimeout(ok, 0));

test("the web view's keys are the browser's own; the editing keys, AltGr and the developer tools' are not", () => {
  const k = (key: string, code: string, m: Partial<KeyLike> = {}) =>
    isBrowserKey({ key, code, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...m });
  for (const [key, code] of [
    ["F5", "F5"],
    ["F3", "F3"],
    ["F7", "F7"],
    ["BrowserBack", "BrowserBack"],
  ] as const) {
    expect(k(key, code), key).toBe(true);
    expect(k(key, code, { shiftKey: true }), `Shift+${key}`).toBe(true);
  }
  expect(k("F5", "F5", { ctrlKey: true })).toBe(true);
  for (const l of ["f", "g", "h", "j", "n", "o", "p", "r", "s", "t", "u"]) {
    const code = `Key${l.toUpperCase()}`;
    expect(k(l, code, { ctrlKey: true }), `Ctrl+${l}`).toBe(true);
    // Ctrl+Shift+J: the developer tools' (below)
    if (l !== "j") expect(k(l.toUpperCase(), code, { ctrlKey: true, shiftKey: true }), `Ctrl+Shift+${l}`).toBe(true);
    expect(k(l, code), l).toBe(false);
    // AltGr (Ctrl+Alt): a character
    expect(k(l, code, { ctrlKey: true, altKey: true }), `AltGr+${l}`).toBe(false);
  }
  // another script's layout: the key's place
  expect(k("к", "KeyR", { ctrlKey: true })).toBe(true);
  expect(k("ArrowLeft", "ArrowLeft", { altKey: true })).toBe(true);
  expect(k("ArrowRight", "ArrowRight", { altKey: true })).toBe(true);
  expect(k("ArrowLeft", "ArrowLeft")).toBe(false);
  for (const l of ["a", "c", "v", "x", "z", "y", "k", "m", "e", "w"]) {
    expect(k(l, `Key${l.toUpperCase()}`, { ctrlKey: true }), `Ctrl+${l}`).toBe(false);
  }
  for (const l of ["i", "j", "c"]) {
    expect(k(l.toUpperCase(), `Key${l.toUpperCase()}`, { ctrlKey: true, shiftKey: true }), `Ctrl+Shift+${l}`).toBe(
      false,
    );
  }
  expect(k("F12", "F12")).toBe(false);
  expect(k("Escape", "Escape")).toBe(false);
});

test("F10 and Alt on their own open a window's menu bar; Shift+F10, AltGr and a key pressed with Alt don't", () => {
  const k = (key: string, code: string, m: Partial<KeyLike> = {}) =>
    isMenuBarKey({ key, code, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...m });
  expect(k("F10", "F10")).toBe(true);
  expect(k("Alt", "AltLeft", { altKey: true })).toBe(true);
  expect(k("Alt", "AltRight")).toBe(true);
  expect(k("F10", "F10", { shiftKey: true })).toBe(false);
  expect(k("AltGraph", "AltRight")).toBe(false);
  expect(k("F4", "F4", { altKey: true })).toBe(false);
  expect(k(" ", "Space", { altKey: true })).toBe(false);
});

test("the menu is wanted in editable text and on a selection", () => {
  const div = document.createElement("div");
  div.textContent = "some words";
  const text = document.createElement("input");
  const box = document.createElement("input");
  box.type = "checkbox";
  const area = document.createElement("textarea");
  const edit = document.createElement("div");
  edit.contentEditable = "true";
  const inner = document.createElement("span");
  edit.append(inner);
  document.body.append(div, text, box, area, edit);
  expect(menuWanted(div, window)).toBe(false);
  expect(menuWanted(text, window)).toBe(true);
  expect(menuWanted(box, window)).toBe(false);
  expect(menuWanted(area, window)).toBe(true);
  expect(menuWanted(inner, window)).toBe(true);
  expect(menuWanted(null, window)).toBe(false);
  const range = document.createRange();
  range.selectNodeContents(div);
  window.getSelection()?.addRange(range);
  expect(menuWanted(document.body, window)).toBe(true);
});

test("the page's theme as the shell takes it", () => {
  const root = document.createElement("html");
  expect(pageTheme(root, true)).toBe(null);
  root.dataset.mode = "dark";
  expect(pageTheme(root, false)).toEqual({ theme: "dark", dark: true });
  root.dataset.mode = "light";
  expect(pageTheme(root, true)).toEqual({ theme: "light", dark: false });
  root.dataset.mode = "system";
  expect(pageTheme(root, true)).toEqual({ theme: "system", dark: true });
  expect(pageTheme(root, false)).toEqual({ theme: "system", dark: false });
  root.dataset.mode = "blue";
  expect(pageTheme(root, true)).toBe(null);
});

test("in a browser nothing is installed", () => {
  const told: unknown[] = [];
  document.documentElement.dataset.mode = "dark";
  const off = installDesktop({
    invoke: (command) => {
      told.push(command);
      return Promise.resolve(null);
    },
  });
  expect(press({ key: "F5", code: "F5" })).toBe(false);
  expect(menu(document.body)).toBe(false);
  expect(told).toEqual([]);
  off();
});

test("in the desktop the web view's keys and menu are kept from it, but what the page took or wants", () => {
  document.documentElement.dataset.mode = "dark";
  const { off } = inShell();
  expect(press({ key: "F5", code: "F5" })).toBe(true);
  expect(press({ key: "r", code: "KeyR", ctrlKey: true })).toBe(true);
  expect(press({ key: "p", code: "KeyP", ctrlKey: true })).toBe(true);
  expect(press({ key: "c", code: "KeyC", ctrlKey: true })).toBe(false);
  expect(press({ key: "a", code: "KeyA" })).toBe(false);
  // F10 and Alt, pressed and let go: the window would wait in a menu bar it doesn't have
  for (const init of [
    { key: "F10", code: "F10" },
    { key: "Alt", code: "AltLeft" },
  ]) {
    expect(press(init), init.key).toBe(true);
    expect(press(init, document.body, "keyup"), `${init.key} let go`).toBe(true);
  }
  expect(press({ key: "F4", code: "F4", altKey: true })).toBe(false);
  expect(press({ key: "F5", code: "F5" }, document.body, "keyup")).toBe(false);
  const field = document.createElement("input");
  document.body.append(field);
  expect(press({ key: "f", code: "KeyF", ctrlKey: true }, field)).toBe(true);
  expect(press({ key: "v", code: "KeyV", ctrlKey: true }, field)).toBe(false);
  expect(menu(document.body)).toBe(true);
  expect(menu(field)).toBe(false);
  // what the page itself took (the phone's right button) stays the page's
  const phone = document.createElement("div");
  phone.addEventListener("contextmenu", (e) => {
    e.preventDefault();
  });
  document.body.append(phone);
  expect(menu(phone)).toBe(true);
  off();
  expect(press({ key: "F5", code: "F5" })).toBe(false);
  expect(press({ key: "Alt", code: "AltLeft" }, document.body, "keyup")).toBe(false);
  expect(menu(document.body)).toBe(false);
});

test("the page's theme is told to the shell at the start and at each change, once", async () => {
  document.documentElement.dataset.mode = "light";
  const { told, off } = inShell();
  expect(told).toEqual([{ command: "window_theme", theme: "light", dark: false }]);
  document.documentElement.dataset.mode = "dark";
  await tick();
  document.documentElement.dataset.hue = "rose";
  await tick();
  document.documentElement.dataset.mode = "dark";
  await tick();
  document.documentElement.dataset.mode = "system";
  await tick();
  expect(told).toEqual([
    { command: "window_theme", theme: "light", dark: false },
    { command: "window_theme", theme: "dark", dark: true },
    // happy-dom's system is light
    { command: "window_theme", theme: "system", dark: false },
  ]);
  off();
  document.documentElement.dataset.mode = "light";
  await tick();
  expect(told).toHaveLength(3);
});

test("the shell is told `data-mode` as `window_theme`; `data-theme` alone tells it nothing", async () => {
  // a page that sets `data-theme` alone has no mode the shell could take
  document.documentElement.dataset.theme = "light";
  const { told, off } = inShell();
  expect(told).toEqual([]);
  document.documentElement.dataset.theme = "dark";
  await tick();
  expect(told).toEqual([]);
  // the mode put on the page: sent as `window_theme` with `theme` (the mode's name) and `dark`, as the shell reads it
  document.documentElement.dataset.mode = "dark";
  await tick();
  expect(told).toEqual([{ command: "window_theme", theme: "dark", dark: true }]);
  off();
  delete document.documentElement.dataset.theme;
});
