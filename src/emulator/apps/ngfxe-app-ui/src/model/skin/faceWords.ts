// SPDX-License-Identifier: MPL-2.0
// The boards' lights and displays as a person reads them in a sentence (their one home, as ./keys.ts is the keys'). A
// face names them by id alone (a light by its group, `ngfxe_desc::light`; a display by its id), so the ids the boards
// use are named here; any other is said as its words.

/** The lights and light groups the boards name, in a sentence. */
const LIGHTS: Readonly<Record<string, string>> = {
  display: "screen light",
  keypad: "keypad light",
  torch: "torch",
  // the 3220's Xpress-on Fun Shell, a cover whose LEDs the app draws
  "fun-shell": "Fun Shell's lights",
};

/** The displays the boards name, in a sentence. */
const DISPLAYS: Readonly<Record<string, string>> = {
  main: "main screen",
  // a fold's outer display
  cover: "outer screen",
};

/** An id's words: its dots and hyphens spaces (`grip.upper-left`: `grip upper left`). */
const words = (id: string) => id.replaceAll(/[.-]/g, " ");

/** A light or light group in a sentence (`keypad light`, `upper-left grip light`, `Fun Shell's lights`); an id not
 *  named here is its words and "light". */
export function lightWords(id: string): string {
  const named = LIGHTS[id];
  if (named !== undefined) return named;
  // the 3220's grip lights, a group at each corner (`grip.upper-left`)
  const grip = /^grip\.([a-z-]+)$/.exec(id)?.[1];
  return grip === undefined ? `${words(id)} light` : `${grip} grip light`;
}

/** A display in a sentence (`main screen`, `outer screen`); an id not named here is its words and "screen". */
export function displayWords(id: string): string {
  return DISPLAYS[id] ?? `${words(id)} screen`;
}
