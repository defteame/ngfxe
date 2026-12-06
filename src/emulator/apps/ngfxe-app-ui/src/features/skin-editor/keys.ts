// SPDX-License-Identifier: MPL-2.0
// How the editor reads a key, the same on every layout. The canvas's keys (arrows, Tab, Enter, Space, the page keys) go
// to the tool only while the canvas or the page has the focus; the editor's keys (letters, Delete, Escape, Ctrl
// commands, zoom) work anywhere but a text field, menu or popover. A letter is read by its `key` where the layout gives
// a Latin one, else by its `code` (KeyP is P on a Cyrillic layout). Shift never arms a tool. Ctrl (⌘) with Z, Y, S, A,
// D, C, X or V is a command; with another letter nothing happens and the hint says to release Ctrl (AltGr typing a
// symbol is not Ctrl). A double click's presses may be 6 px apart for a mouse, 12 for a pen, 24 for a finger. A
// pointer's press on a control that arms the canvas moves the focus to it (`focusCanvas`).

/** What a key's event tells: its key, its place on the keyboard, the modifiers held. */
export interface KeyLike {
  readonly key: string;
  readonly code: string;
  readonly shiftKey: boolean;
  readonly altKey: boolean;
  readonly ctrlKey: boolean;
  readonly metaKey: boolean;
  getModifierState?(key: string): boolean;
}

/** Whether Ctrl (⌘ on a Mac) is held for a command: AltGr typing a symbol is not. */
export function modHeld(e: KeyLike): boolean {
  if (!(e.ctrlKey || e.metaKey)) return false;
  const altGr = typeof e.getModifierState === "function" && e.getModifierState("AltGraph");
  return !(altGr && e.key.length === 1);
}

/** A letter's key as a Latin letter, lower case: its `key` where the layout gives one, else its `code`'s (KeyP: p);
 *  null for a key that is no letter. */
export function letterOf(e: Pick<KeyLike, "key" | "code">): string | null {
  if (/^[a-z]$/i.test(e.key)) return e.key.toLowerCase();
  // a letter of another script (one character, a letter's): the key's place says which
  const m = /^Key([A-Z])$/.exec(e.code);
  return m !== null && e.key.length === 1 && /\p{L}/u.test(e.key) ? (m[1] ?? "").toLowerCase() : null;
}

/** A key as the editor's tools take it (`KeyIn.key`): a letter of another script as its Latin letter (its case
 *  kept by Shift), every other key as it is. */
export function keyOf(e: Pick<KeyLike, "key" | "code" | "shiftKey">): string {
  if (/^[a-z]$/i.test(e.key)) return e.key;
  const l = letterOf(e);
  return l === null ? e.key : e.shiftKey ? l.toUpperCase() : l;
}

/** The canvas's own keys: a tool takes them only while the canvas or the page has the focus. */
const CANVAS_KEYS = new Set([
  "ArrowLeft",
  "ArrowRight",
  "ArrowUp",
  "ArrowDown",
  "Tab",
  "Enter",
  " ",
  "PageUp",
  "PageDown",
]);

/** Whether `key` is the canvas's to take, not the editor's at large. */
export function canvasScoped(key: string): boolean {
  return CANVAS_KEYS.has(key);
}

/** The letters Ctrl (⌘) makes a command of the editor's: undo, redo, save, all, duplicate, copy, cut, paste. */
export const COMMAND_LETTERS: ReadonlySet<string> = new Set(["z", "y", "s", "a", "d", "c", "x", "v"]);

/** Whether this is a Mac's keyboard (⌘ in the words). */
function onMac(): boolean {
  return typeof navigator !== "undefined" && /mac/i.test(navigator.platform);
}

/** What a tool's letter held with Ctrl says: to let go of Ctrl to use it. */
export function ctrlHeldWords(letter: string, tool: string): string {
  return `Release ${onMac() ? "⌘" : "Ctrl"} to use the ${tool} (${letter.toUpperCase()})`;
}

/** How far apart two presses may be to be a double click, screen pixels, by the pointer. */
export const DOUBLE_PX: Readonly<Record<"mouse" | "pen" | "touch", number>> = { mouse: 6, pen: 12, touch: 24 };

/** The canvas given the keyboard's focus. */
export function focusCanvas(): void {
  document.querySelector<HTMLElement>('[data-skin-canvas] [role="application"]')?.focus();
}
