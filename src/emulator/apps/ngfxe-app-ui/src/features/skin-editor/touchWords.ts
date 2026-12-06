// SPDX-License-Identifier: MPL-2.0
// The hint line's words for a person who works by touch: the tools say what a mouse and keys do
// ("click", "Shift+click", "Space: pan"), and under a finger the same words are said as a finger does them — a click a
// tap, a double-click a double-tap, Shift held the **Constrain** latch and Ctrl (⌘) held **No snap** (`./latches.ts`),
// Space and + and − the fingers' own pan and pinch, Undo the top row's button. A part of the words that only a key
// does, and that no latch or finger stands in for (Alt, Enter, Escape, Tab, `[ ]`, Shift+L, the arrows), is left out
// where it stands alone; within a sentence, a key's name is left as it is.

/** The parts said only by keys: a part of the hint (between " · ") that begins so is left out under a finger. */
const KEYS_ONLY = /^(Alt\b|Alt\+|Enter\b|Escape\b|Space\b(?!: pan)|Tab\b|Shift\+Tab\b|\[ \]|Shift\+L\b|the arrows\b)/;

/** Each part's words as a finger does them, in order: the longer names first. */
const TOUCH: readonly (readonly [RegExp, string])[] = [
  [/Hold Ctrl \(⌘ on a Mac\) while dragging/g, "Turn No snap on"],
  [/Undo: Ctrl\+Z/g, "Undo (↶)"],
  [/Shift\+M: make it symmetric/g, "Mirror ▾ › Make symmetric"],
  [/Space: pan/g, "two fingers: pan"],
  [/\+ and −: zoom/g, "pinch: zoom"],
  [/ or Enter:/g, ":"],
  [/Shift\+click/g, "Constrain + tap"],
  [/Ctrl \(⌘ on a Mac\)|Ctrl\/Cmd|\bCtrl\b(?!\+)|⌘(?!\w)/g, "No snap"],
  [/\bShift\b(?!\+)/g, "Constrain"],
  [/Double-click/g, "Double-tap"],
  [/double-click/g, "double-tap"],
  [/\bClick\b/g, "Tap"],
  [/\bclicks\b/g, "taps"],
  [/\bclicked\b/g, "tapped"],
  [/\bclick\b/g, "tap"],
];

/** The hint's `words` as a finger does them. */
export function touchWords(words: string): string {
  const parts = words.split(" · ");
  const kept = parts.filter((p) => !KEYS_ONLY.test(p));
  return (kept.length > 0 ? kept : parts).map((p) => TOUCH.reduce((w, [re, to]) => w.replace(re, to), p)).join(" · ");
}
