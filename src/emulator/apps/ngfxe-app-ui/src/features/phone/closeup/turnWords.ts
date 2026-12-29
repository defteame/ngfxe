// SPDX-License-Identifier: MPL-2.0
// The names of what turns the page under a phone on its side, one each, the same in the page's note (`./TurnHint.tsx`)
// and in the View menu (`../registry/commands.ts`).

/** The page turns by itself, as the device does. */
export const FOLLOW = "Turn with my phone";

/** The one that turns it by hand (`./turnActs.ts`'s `turnRound`) says what its next press does, by how often it was
 *  pressed (`PageTurn.times`): the bar, the menus and the notes turn, as the phone lies already; all of it goes to the
 *  other side; and what is the page's stands up again. */
export const roundWords = (times: number): string =>
  times === 0 ? "Turn the menus" : times === 1 ? "Turn the other way" : "Turn the menus back";
