// SPDX-License-Identifier: MPL-2.0
// How long each item of the phone's bar is (`../../features/phone/shell/PhoneStatusLine.tsx`), from the length of the
// glass's edge the bar lies on: one table for the row under the stage, one for the rail along the side of a page on its
// side, for every phone alike. The bar is drawn with these lengths (`../../features/phone/shell/PhoneBar.module.css`),
// so what is counted here is what stands there.
//
// Nothing of the bar is ever left out from 320 px up: the speed, the network's bars and the sound, then the lid of a
// phone that opens, View, the app's button and the toggle, each control with its sign. A short edge first takes the same
// share of its room from every item; where that is not enough the gauge beside the speed's figure goes. A long one has
// the machine's time too, then the cell's name. Only what is live or wrong and has no place of its own (the camera and
// the microphone in use, *Not saved*, a gateway that fails) takes the room of the network's bars, then of the sound and
// of the speed; a sound the browser holds back stays, whatever else goes.

import type { BarShape } from "./shell";

/** The word of the app's own button, in every bar and on every phone, and the name of the sheet it opens. */
export const APP_WORD = "App";

/** How the bar lies: the row under the stage, or the rail along the side. */
export type LineForm = "row" | "rail";

/** An item of the bar by its registration's id (`../../features/phone/registry/meters.tsx`, `stage.tsx`), and what
 *  stands between the items: what is free before the first (`start`), the gap within a group, the rule between the
 *  groups. `number` is the speed without its gauge, `told` the lid that says in full what it does, `lamp` a sign of what
 *  is live or wrong, `unsaved` *Not saved* in words and `mark` its sign alone. */
type LineItem =
  | "start"
  | "gap"
  | "rule"
  | "speed"
  | "number"
  | "network"
  | "sound"
  | "lamp"
  | "unsaved"
  | "mark"
  | "move"
  | "told"
  | "view"
  | "app"
  | "hide";

/** Each item's length along the glass, CSS pixels: with all its room, and the least. */
const LENGTHS: Readonly<Record<LineForm, Readonly<Record<LineItem, readonly [full: number, least: number]>>>> = {
  row: {
    start: [10, 4],
    gap: [2, 0],
    rule: [5, 5],
    speed: [72, 72],
    number: [44, 44],
    network: [44, 32],
    sound: [44, 32],
    lamp: [44, 32],
    unsaved: [72, 72],
    mark: [44, 32],
    move: [56, 47],
    told: [88, 79],
    view: [64, 57],
    app: [60, 54],
    hide: [44, 44],
  },
  // what is free before the first and past the last is the glass's own there (`RAIL_END`)
  rail: {
    start: [0, 0],
    gap: [2, 0],
    rule: [9, 8],
    speed: [64, 44],
    number: [44, 32],
    network: [44, 32],
    sound: [44, 32],
    lamp: [44, 32],
    unsaved: [44, 32],
    mark: [44, 32],
    move: [64, 44],
    told: [64, 44],
    view: [64, 44],
    app: [64, 44],
    hide: [44, 44],
  },
};

/** The items that are a sign alone. */
const SIGNS: readonly LineItem[] = ["network", "sound", "lamp", "mark"];

/** What a rail leaves free at either end, the glass's round corner, CSS pixels, where the safe area there is less. */
export const RAIL_END = 14;

/** What the row needs beside all the rest for the machine's time, and for the cell's name after it, CSS pixels. */
const CLOCK = 103;
const CELL = 100;

/** What of the bar is not the same for every phone and every moment. */
export interface LineHas {
  /** The phone opens: its lid is among the controls. */
  lid?: boolean;
  /** The lid stands out and says in full what it does, where there is the room. */
  told?: boolean;
  /** The phone has failed: no speed. */
  failed?: boolean;
  /** The sound's sign says what is wrong: the browser holds the sound back, or the phone wants a microphone. */
  held?: boolean;
  /** How many signs of what is live or wrong stand among the status. */
  lamps?: number;
  /** *Not saved* does. */
  unsaved?: boolean;
}

/** What the phone's bar holds: its signs and figures, never their long words. */
export interface LineShape extends BarShape {
  form: LineForm;
  /** The lid that stands out says in full what it does, else its short word. */
  whole: boolean;
  /** How long each item is, CSS pixels. */
  long: Readonly<Partial<Record<LineItem, number>>>;
}

/** What the bar can leave out for what is live or wrong, in this order. */
type Gone = "network" | "sound" | "speed";

/** Which forms the bar's items have, and which of them are gone. */
interface Forms {
  gone: readonly Gone[];
  gauge: boolean;
  /** *Not saved* in words. */
  worded: boolean;
  whole: boolean;
}

/** The bar's items in their order, with what stands between them. */
function itemsOf(has: LineHas, { gone, gauge, worded, whole }: Forms): LineItem[] {
  const status: LineItem[] = [
    ...(has.failed === true || gone.includes("speed") ? [] : [gauge ? ("speed" as const) : ("number" as const)]),
    ...(gone.includes("network") ? [] : ["network" as const]),
    ...(gone.includes("sound") ? [] : ["sound" as const]),
    ...Array.from({ length: has.lamps ?? 0 }, () => "lamp" as const),
    ...(has.unsaved === true ? [worded ? ("unsaved" as const) : ("mark" as const)] : []),
  ];
  const controls: LineItem[] = [
    ...(has.lid === true ? [whole ? ("told" as const) : ("move" as const)] : []),
    "view",
    "app",
  ];
  const spaced = (group: LineItem[]) => group.flatMap((i, n) => (n === 0 ? [i] : ["gap" as const, i]));
  return ["start", ...spaced(status), "rule", ...spaced(controls), "hide"];
}

/** What the phone's bar holds, and how long each item is, on an edge with `room` CSS pixels for it (a rail's less what is
 *  free at its ends, `RAIL_END`). */
export function lineShape(form: LineForm, room: number, has: LineHas = {}): LineShape {
  const table = LENGTHS[form];
  const sum = (items: readonly LineItem[], at: 0 | 1) => items.reduce((n, i) => n + table[i][at], 0);
  const drops: readonly (readonly Gone[])[] =
    has.held === true
      ? [[], ["network"], ["network", "speed"]]
      : [[], ["network"], ["network", "sound"], ["network", "sound", "speed"]];
  // the longer word stands only where it fits with nothing gone but the gauge, and in the row alone
  const leastOf = (forms: Forms) => sum(itemsOf(has, forms), 1);
  const whole =
    has.lid === true &&
    has.told === true &&
    form === "row" &&
    leastOf({ gone: [], gauge: false, worded: false, whole: true }) <= room;
  // *Not saved* keeps its words before the gauge, and gives them up before anything goes
  const tries = drops.flatMap((gone): Forms[] =>
    (form === "row" ? [true, false] : [false]).flatMap((worded) =>
      [true, false].map((gauge) => ({ gone, gauge, worded, whole })),
    ),
  );
  // where even that is too long (everything live and wrong at once on the shortest edge) the signs alone get shorter
  const forms = tries.find((t) => leastOf(t) <= room) ??
    tries.at(-1) ?? { gone: [], gauge: false, worded: false, whole };
  const { gone, gauge, worded } = forms;
  const items = itemsOf(has, forms);
  const [full, least] = [sum(items, 0), sum(items, 1)];
  const share = full <= room ? 0 : Math.min(1, (full - room) / (full - least));
  const signs = items.filter((i) => SIGNS.includes(i)).length;
  const under = Math.max(0, least - room) / Math.max(1, signs);
  const long: Partial<Record<LineItem, number>> = Object.fromEntries(
    items.map((i) => [
      i,
      Math.max(0, Math.floor(table[i][0] - share * (table[i][0] - table[i][1]) - (SIGNS.includes(i) ? under : 0))),
    ]),
  );
  const rest = form === "row" && gone.length === 0 && gauge ? room - full : 0;
  const cell = rest >= CLOCK + CELL;
  if (cell) long.network = table.network[0] + CELL;
  return {
    form,
    steps: false,
    cell,
    levels: false,
    live: false,
    words: false,
    gauge,
    clock: rest >= CLOCK,
    speed: !gone.includes("speed"),
    network: !gone.includes("network"),
    sound: !gone.includes("sound"),
    unsaved: worded,
    hint: false,
    size: false,
    whole,
    long,
  };
}

/** The lengths as the bar's style sheet reads them (`--line-…`): the speed's, the lid's and *Not saved*'s by one name
 *  each, whichever form they have. */
export function lineStyle({ long }: LineShape): Record<`--line-${string}`, string> {
  const { number, told, mark, ...rest } = long;
  const all = {
    ...rest,
    ...(number === undefined ? {} : { speed: number }),
    ...(told === undefined ? {} : { move: told }),
    ...(mark === undefined ? {} : { unsaved: mark }),
  };
  return Object.fromEntries(Object.entries(all).map(([item, px]) => [`--line-${item}`, `${String(px)}px`]));
}
