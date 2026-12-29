// SPDX-License-Identifier: MPL-2.0
// The page in a desktop window (`docs/architecture/apps.md#the-desktop-app`): what a program's own window does that a
// browser does not, in the shells' web view only (`inDesktop()`: the emulator's desktop app and the firmware studio
// alike). `installDesktop` puts it on the page once, at its start, after the page's theme is on its root. What only one
// program's shell answers belongs to that program's page (the emulator's: `@ngfxe/core/desktop`).
//
// - The theme: the page's colour mode (`data-mode` on the document's root: dark, light or system, `@ngfxe/ui-kit`'s
//   mode) and whether what shows is dark (system: `prefers-color-scheme`) go to the shell (`window_theme`, its `theme`
//   the mode's name) at the start and at each change. The shell gives the title bar the page's theme (the system's own
//   for system) and the window's background the page's (no white before the first paint or while the window grows),
//   and keeps the choice for the next start.
// - No web view menu: the right button's menu the web view would show (Back, Refresh, Save as, Print…) is suppressed,
//   except in editable text and on a selection, where Cut, Copy and Paste are wanted; what takes the right button
//   itself (the phone's keys) has cancelled it already.
// - No browser keys: what the web view does with a key nothing on the page took is suppressed: reload (F5, Ctrl+R,
//   Ctrl+Shift+R, with a running phone on the page), find (Ctrl+F, F3, Ctrl+G), print (Ctrl+P), save the page (Ctrl+S),
//   its source (Ctrl+U), open (Ctrl+O), downloads and history (Ctrl+J, Ctrl+H), a new window (Ctrl+N, Ctrl+T), back
//   and forward (Alt+←, Alt+→, the keyboard's own keys), caret browsing (F7). The developer tools' keys (in a
//   development build) and the editing keys (Ctrl+A, C, V, X, Z) are left alone, and so is Ctrl+Alt (AltGr: a
//   character).
// - No menu bar by a key: F10 and Alt on their own, which nothing on the page took, would open the window's menu bar.
//   It has none, and yet Windows waits there for the next key or click, the web view with it: the page stands still.
//   Alt is taken at its release too, so a shortcut with Alt doesn't end there either. Alt+F4 and Alt+Space stay the
//   system's, Shift+F10 the page's (a row's menu).
//
// The listeners are the window's, in the bubble phase: the page's own handlers (React's at its root, the app's keys in
// the capture phase) have had the event, and a shortcut of theirs has cancelled it already (none checks whether an
// event was cancelled before it, so the order does not matter to them). The listeners cancel the web view's default
// only: the event goes on. The shell itself makes the window's title follow the document's (Tauri's document title
// hook).

import { inDesktop } from "./transport.ts";

/** A key as the guard reads it (a `KeyboardEvent`'s fields). */
export interface KeyLike {
  key: string;
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

/** The shell's IPC (Tauri's `invoke`). */
export type Invoke = (command: string, args: Record<string, unknown>) => Promise<unknown>;

/** The keys the web view acts on whatever the modifiers (`code` or `key`). */
const ALWAYS: ReadonlySet<string> = new Set([
  "F3",
  "F5",
  "F7",
  "BrowserBack",
  "BrowserForward",
  "BrowserRefresh",
  "BrowserSearch",
  "BrowserFavorites",
  "BrowserHome",
  "BrowserStop",
]);

/** The letters the web view acts on with Ctrl (with or without Shift). */
const LETTERS: ReadonlySet<string> = new Set(["f", "g", "h", "j", "n", "o", "p", "r", "s", "t", "u"]);

/** The letter a key with Ctrl is, as the web view reads it: the layout's Latin letter, else (another script's layout)
 *  the key's place. */
function letterOf(e: KeyLike): string | null {
  if (/^[a-z]$/i.test(e.key)) return e.key.toLowerCase();
  return /^Key[A-Z]$/.test(e.code) ? e.code.slice(3).toLowerCase() : null;
}

/** Whether the web view would act on `e` itself: a browser key, suppressed in the desktop. */
export function isBrowserKey(e: KeyLike): boolean {
  if (ALWAYS.has(e.code) || ALWAYS.has(e.key)) return true;
  const mod = e.ctrlKey || e.metaKey;
  if (e.altKey && !mod) return e.key === "ArrowLeft" || e.key === "ArrowRight";
  // Ctrl+Alt is AltGr: a character
  if (!mod || e.altKey) return false;
  const k = letterOf(e);
  if (k === null) return false;
  // the developer tools' (Ctrl+Shift+I, J, C), where a build has them
  if (e.shiftKey && (k === "i" || k === "j" || k === "c")) return false;
  return LETTERS.has(k);
}

/** Whether `e` on its own opens a window's menu bar: F10, and Alt itself (`AltGraph` is another key). */
export function isMenuBarKey(e: KeyLike): boolean {
  return e.key === "Alt" || (e.code === "F10" && !e.shiftKey);
}

/** The text inputs: a menu of Cut, Copy and Paste is theirs. */
const TEXT_INPUTS: ReadonlySet<string> = new Set(["text", "search", "url", "tel", "email", "password", "number"]);

/** Whether the right button's menu is wanted where it was asked for (`target`): editable text, or a selection. */
export function menuWanted(target: EventTarget | null, win: Window): boolean {
  const sel = win.getSelection();
  if (sel !== null && !sel.isCollapsed && sel.toString().trim() !== "") return true;
  const el = target instanceof Element ? target.closest("input, textarea, [contenteditable]") : null;
  if (el instanceof HTMLInputElement) return TEXT_INPUTS.has(el.type);
  if (el instanceof HTMLTextAreaElement) return true;
  return el instanceof HTMLElement && el.isContentEditable;
}

/** The page's theme as the shell takes it (`window_theme`): the mode chosen (`data-mode`), and whether what shows is
 *  dark; null before the page has one. */
export function pageTheme(root: HTMLElement, systemDark: boolean): { theme: string; dark: boolean } | null {
  const t = root.dataset.mode;
  if (t !== "dark" && t !== "light" && t !== "system") return null;
  return { theme: t, dark: t === "dark" || (t === "system" && systemDark) };
}

/** Tauri's `invoke`, loaded when first called (its chunk is the desktop's alone). */
export const tauriInvoke: Invoke = (command, args) =>
  import("@tauri-apps/api/core").then(({ invoke }) => invoke(command, args));

/** Puts the desktop's ways on the page when it is in the shells' web view; returns a function that takes them off.
 *  `invoke`: the shell's IPC (tests give their own). */
export function installDesktop(options: { win?: Window; invoke?: Invoke } = {}): () => void {
  if (!inDesktop()) return () => undefined;
  const win = options.win ?? window;
  const invoke = options.invoke ?? tauriInvoke;
  const keydown = (e: KeyboardEvent) => {
    if (!e.defaultPrevented && (isBrowserKey(e) || isMenuBarKey(e))) e.preventDefault();
  };
  const keyup = (e: KeyboardEvent) => {
    if (!e.defaultPrevented && isMenuBarKey(e)) e.preventDefault();
  };
  const contextmenu = (e: MouseEvent) => {
    if (!e.defaultPrevented && !menuWanted(e.target, win)) e.preventDefault();
  };
  win.addEventListener("keydown", keydown);
  win.addEventListener("keyup", keyup);
  win.addEventListener("contextmenu", contextmenu);

  const root = win.document.documentElement;
  const media = typeof win.matchMedia === "function" ? win.matchMedia("(prefers-color-scheme: dark)") : null;
  let told = "";
  const tell = () => {
    const now = pageTheme(root, media?.matches === true);
    if (now === null) return;
    const said = `${now.theme} ${now.dark}`;
    if (said === told) return;
    told = said;
    // a shell that did not take it (it is closing): sent again at the next change
    void invoke("window_theme", now).catch(() => {
      if (told === said) told = "";
    });
  };
  const observer = new MutationObserver(tell);
  observer.observe(root, { attributes: true, attributeFilter: ["data-mode"] });
  media?.addEventListener("change", tell);
  tell();
  return () => {
    win.removeEventListener("keydown", keydown);
    win.removeEventListener("keyup", keyup);
    win.removeEventListener("contextmenu", contextmenu);
    observer.disconnect();
    media?.removeEventListener("change", tell);
  };
}
