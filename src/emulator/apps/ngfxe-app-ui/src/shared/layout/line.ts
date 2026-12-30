// SPDX-License-Identifier: MPL-2.0
// What the phone's bar holds (`../../features/phone/shell/PhoneStatusLine.tsx`), from the length of the glass's edge it
// lies on: one rule for the row under the stage and for the rail along the side of a page on its side, for every phone
// alike.
//
// Each item is as long as what it draws, and no room is kept for words that are not there. The status stands at the
// bar's start, as far from the glass's end as the arrow's sign is from the other, and the controls stand before the
// arrow. One gap is between any two neighbours, the arrow included, and what the edge has more is free, between the two
// groups. There the speed stands, the last of the status: its figure changes its length, and nothing moves with it. The
// style sheet does that (`../../features/phone/shell/PhoneBar.module.css`); here is what the bar holds and how large the
// gap is: `MOST` where there is the room, and never less than `LEAST`.
//
// The lid of a phone that opens says in full what it does until somebody has opened one, then in one short word. The
// bar is laid out for the longer word either way, where there is room for it at all: the shorter one ends where it
// ended, so a press on the lid moves nothing beside it, the first one too.
//
// Where it would be less, something of the bar goes, whole and in one order: the gauge beside the speed's figure, the
// speed, the network's bars, all of which the menu's Status says too. What comes and goes (the camera and the microphone
// in use or refused, a gateway that fails, *Not saved*) stands before the speed and leaves the gap as it is: where the
// free room is too little for it the network's bars go, and it has their place. It never goes itself, nor do the lid of
// a phone that opens, View, the app's button and the arrow.

import type { BarShape } from "./shell";

/** The word of the app's own button, in every bar and on every phone, and the name of the sheet it opens. */
export const APP_WORD = "App";

/** How the bar lies: the row under the stage, or the rail along the side. */
export type LineForm = "row" | "rail";

/** An item of the bar by its registration's id (`../../features/phone/registry/meters.tsx`, `stage.tsx`). `number` is the
 *  speed without its gauge, `signs` what is live or wrong, `told` the lid that says in full what it does, `unsaved` *Not
 *  saved* in words and `mark` its sign alone, `diag` a development build's diagnostics mark. */
type LineItem =
  "speed" | "number" | "network" | "signs" | "unsaved" | "mark" | "diag" | "move" | "told" | "view" | "app";

/** How long what each item draws is along the glass, CSS pixels, with a pixel or two to spare for another font: in the
 *  row its sign beside its word, in the rail over it, a word there as high as its capitals. */
const DRAWN: Readonly<Record<LineForm, Readonly<Record<LineItem, number>>>> = {
  row: {
    speed: 60,
    number: 39,
    network: 18,
    signs: 16,
    unsaved: 62,
    mark: 16,
    diag: 16,
    move: 41,
    told: 78,
    view: 52,
    app: 46,
  },
  rail: {
    speed: 28,
    number: 10,
    network: 14,
    signs: 14,
    unsaved: 14,
    mark: 14,
    diag: 14,
    move: 28,
    told: 28,
    view: 27,
    app: 29,
  },
};

/** The gap between what two items draw, CSS pixels, where the edge is long enough: so that a sign alone has a finger's
 *  44 px with it. */
export const MOST: Readonly<Record<LineForm, number>> = { row: 28, rail: 30 };

/** The least, on the shortest edges: well more than between an item's own sign and its word (6 px). */
export const LEAST: Readonly<Record<LineForm, number>> = { row: 10, rail: 8 };

/** The arrow's place, from the edge's end, CSS pixels: a finger's middle and half the sign
 *  (`../../features/phone/shell/BarCorner.module.css`, `../../features/phone/shell/PhoneBar.module.css`). No item is
 *  ever in it. */
export const ARROW: Readonly<Record<LineForm, number>> = { row: 31, rail: 32 };

/** What a rail leaves free at either end, the glass's round corner, CSS pixels, where the safe area there is less. */
export const RAIL_END = 14;

/** Where the first item begins, CSS pixels from the glass's end: where the arrow's sign ends from the other. */
export const START: Readonly<Record<LineForm, number>> = { row: 13, rail: 27 };

/** What of the bar is not the same for every phone and every moment. */
export interface LineHas {
  /** The phone opens: its lid is among the controls. */
  lid?: boolean;
  /** The lid stands out and says in full what it does, where there is the room. */
  told?: boolean;
  /** The phone has failed: no speed. */
  failed?: boolean;
  /** Something is live or wrong: its signs stand in the bar. */
  placed?: boolean;
  /** *Not saved* does. */
  unsaved?: boolean;
  /** A development build's diagnostics mark does. */
  diag?: boolean;
}

/** What the phone's bar holds: its signs and figures, never their long words. */
export interface LineShape extends BarShape {
  form: LineForm;
  /** The lid that stands out says in full what it does, else its short word: the room for it is the same. */
  whole: boolean;
  /** The gap between two items, CSS pixels. */
  gap: number;
}

type Gone = "speed" | "network";

/** Which forms the bar's items have, and which of them are gone. */
interface Forms {
  gone: readonly Gone[];
  gauge: boolean;
  /** *Not saved* in words. */
  worded: boolean;
  /** The lid has the room of what it says in full, whichever of its words stands there. */
  roomy: boolean;
}

/** What goes for the items that are always there, in this order. */
const LESS: readonly Pick<Forms, "gone" | "gauge">[] = [
  { gone: [], gauge: true },
  { gone: [], gauge: false },
  { gone: ["speed"], gauge: false },
  { gone: ["speed", "network"], gauge: false },
];

/** And for what comes and goes. */
const ROOM: readonly Pick<Forms, "gone" | "gauge" | "worded">[] = [
  { gone: [], gauge: true, worded: true },
  { gone: [], gauge: true, worded: false },
  { gone: ["network"], gauge: true, worded: false },
  { gone: ["network"], gauge: false, worded: false },
  { gone: ["network", "speed"], gauge: false, worded: false },
];

/** The bar's items in their order. */
function itemsOf(has: LineHas, { gone, gauge, worded, roomy }: Forms): LineItem[] {
  return [
    ...(gone.includes("network") ? [] : ["network" as const]),
    ...(has.placed === true ? ["signs" as const] : []),
    ...(has.unsaved === true ? [worded ? ("unsaved" as const) : ("mark" as const)] : []),
    ...(has.failed === true || gone.includes("speed") ? [] : [gauge ? ("speed" as const) : ("number" as const)]),
    ...(has.diag === true ? ["diag" as const] : []),
    ...(has.lid === true ? [roomy ? ("told" as const) : ("move" as const)] : []),
    "view",
    "app",
  ];
}

/** What the phone's bar holds on an edge with `room` CSS pixels for it, from where its first item begins (`START`) to its
 *  end (a rail's less `RAIL_END`). */
export function lineShape(form: LineForm, room: number, has: LineHas = {}): LineShape {
  // the gap that all of it leaves room for: one after each item, the last one's before the arrow
  const gapOf = (what: LineHas, forms: Forms) => {
    const items = itemsOf(what, forms);
    const drawn = items.reduce((n, i) => n + DRAWN[form][i], 0);
    return (room - ARROW[form] - drawn) / items.length;
  };
  // the bar as it stands while the phone runs, without what comes and goes: that gives the gap
  const calm: LineHas = { ...has, failed: false, placed: false, unsaved: false };
  // the longer word has its room where it fits with nothing gone, in the row alone; the short one stands in the same
  const roomy =
    has.lid === true &&
    form === "row" &&
    gapOf(calm, { gone: [], gauge: true, worded: false, roomy: true }) >= LEAST[form];
  const stands = LESS.map((f): Forms => ({ ...f, worded: false, roomy }));
  const usual = stands.find((f) => gapOf(calm, f) >= LEAST[form]) ??
    stands.at(-1) ?? { gone: [], gauge: false, worded: false, roomy };
  // where even the last is too long the gap alone gets less
  const gap = Math.min(MOST[form], gapOf(calm, usual));
  let forms = usual;
  if (has.placed === true || has.unsaved === true) {
    const tries = ROOM.filter((f) => form === "row" || !f.worded).map((f): Forms => ({
      gone: [...new Set([...usual.gone, ...f.gone])],
      gauge: usual.gauge && f.gauge,
      worded: f.worded,
      roomy,
    }));
    forms = tries.find((f) => gapOf(has, f) >= gap - 0.01) ?? tries.at(-1) ?? usual;
  }
  return {
    form,
    live: false,
    relay: false,
    words: false,
    gauge: forms.gauge,
    speed: !forms.gone.includes("speed"),
    network: !forms.gone.includes("network"),
    unsaved: forms.worded,
    mark: false,
    cell: false,
    hint: false,
    size: false,
    whole: roomy && has.told === true,
    gap: Math.min(gap, gapOf(has, forms)),
  };
}
