// SPDX-License-Identifier: MPL-2.0
// The operations that change a skin's structure: looks (add, rename, id, swatch, wears, colours, kind, duplicate,
// delete, move), views (add, side or pose, delete, duplicate), outlines copied between views, and a shape's name. Each
// is pure: it returns the new document with its undo step's words (`step`), what is said (`said`), the view to show and
// the node to select, or a refusal. The Structure panel runs an operation before it is asked, to turn its action off
// with the refusal as the reason (the limits of `docs/formats/skin.md`). What a deletion or kind change would delete is
// counted apart (`lookLoss`, `viewLoss`, `kindLoss`), so the panel asks first only where placed work would be lost. A
// picture leaves the skin once no view draws it.

import {
  SKIN5,
  type Skin5Colours,
  type Skin5GenericLook,
  type Skin5Look,
  type Skin5Package,
  type Skin5PictureLook,
  type Skin5Source,
  type Skin5View,
} from "@ngfxe/core";

import { colourRefusal, LOOK_COLOURS } from "../skin/looks";
import { listWords } from "./byHand";
import { copyInto, viewWords, type OutlineKind } from "./copyOutlines";
import { setField, viewAt, type NewPicture, type ShapeRef, type SkinDoc, type ViewRef } from "./document";
import { filesNamed, pictureFile, pictureFiles, posesOf } from "./pictures";
import { countWords, LIMITS, lookIdFrom, lookIdRefusal, type ListKind, type NodeRef } from "./structure";

/** An operation's outcome, or why it is refused. */
export type OpResult =
  | {
      readonly doc: SkinDoc;
      readonly step: string;
      readonly said: string;
      readonly show?: ViewRef;
      readonly node?: NodeRef;
    }
  | { readonly refused: string };

export function isRefused(r: OpResult): r is { readonly refused: string } {
  return "refused" in r;
}

/** A picture added with its rights: the name it was picked under (filed under a free name), its bytes, credit,
 *  licence, terms and sources. */
export interface PictureIn {
  readonly file: string;
  readonly picture: NewPicture;
  readonly credit: string;
  readonly licence?: string;
  readonly terms?: string;
  readonly sources?: readonly Skin5Source[];
}

/** Outlines copied into a view: from which view, which lists, and whether they fill only what the view lacks
 *  (`missing`) or replace it (`replace`). */
export interface CopySpec {
  readonly from: ViewRef;
  readonly lists: readonly ListKind[];
  readonly mode: "missing" | "replace";
}

/** What an operation would delete (frames not counted); all three 0: nothing placed is lost and the panel asks
 *  nothing. */
export interface Loss {
  readonly views: number;
  readonly outlines: number;
  readonly pictures: number;
}

export interface ViewSlot {
  readonly side: Skin5View["side"];
  readonly pose?: string | readonly string[];
}

const no = (refused: string): OpResult => ({ refused });

const count = (n: number, one: string): string => countWords(n, one, `${one}s`);

/** An ordinal word, `first` to `sixteenth`. */
function ordinal(n: number): string {
  const words = ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth"];
  const teens = ["eleventh", "twelfth", "thirteenth", "fourteenth", "fifteenth", "sixteenth"];
  return words[n - 1] ?? teens[n - 11] ?? `${String(n)}th`;
}

/** `a` or `an` before a word. */
const article = (w: string): string => (/^[aeiou]/i.test(w) ? `an ${w}` : `a ${w}`);

export const SIDES: readonly Skin5View["side"][] = SKIN5.sides;

/** A slot's poses, as a list. */
const posesIn = (pose: string | readonly string[] | undefined): readonly string[] =>
  typeof pose === "string" ? [pose] : (pose ?? []);

/** A pose as the format writes it: one a word, several a list, none no field. */
function poseField(pose: string | readonly string[] | undefined): { pose?: string | string[] } {
  const list = [...new Set(posesIn(pose))];
  return list.length === 0 ? {} : list.length === 1 ? { pose: list[0] ?? "" } : { pose: list };
}

/** A view's side and poses in words: `front`, `open front`, `closed, open back`. */
function slotWords(s: ViewSlot): string {
  const poses = posesIn(s.pose);
  return poses.length === 0 ? s.side : `${poses.join(", ")} ${s.side}`;
}

function posesOfDoc(doc: SkinDoc): readonly string[] {
  const out = new Set<string>();
  for (const l of doc.manifest.looks) {
    if (l.kind !== "picture") continue;
    for (const v of l.views) for (const p of posesOf(v)) out.add(p);
  }
  return [...out];
}

/** The pose rule for a new view of `pose` and `scale` (`poses`: the face's, none on a phone with one). */
function poseRefusal(poses: readonly string[], pose: string | readonly string[] | undefined, scale?: number) {
  const given = posesIn(pose);
  if (poses.length > 0) {
    if (given.length === 0 || scale === undefined || !(scale > 0)) {
      return "On a phone with several poses every view needs a pose and a scale.";
    }
    const unknown = given.find((p) => !poses.includes(p));
    if (unknown !== undefined) return `The phone has no pose ${unknown}.`;
  } else if (given.length > 0) {
    return "On a phone with one pose no view has a pose.";
  }
  return null;
}

const withManifest = (doc: SkinDoc, m: Skin5Package): SkinDoc => ({ ...doc, manifest: m });

/** The looks replaced; each unchanged look stays the same object. */
const withLooks = (doc: SkinDoc, looks: readonly Skin5Look[]): SkinDoc =>
  withManifest(doc, { ...doc.manifest, looks: [...looks] });

/** The document without the new pictures and built-in marks no view names any more. */
function pruned(doc: SkinDoc): SkinDoc {
  const used = filesNamed(doc.manifest);
  const pictures = new Map([...doc.pictures].filter(([f]) => used.has(f)));
  const builtin = new Set([...doc.builtin].filter((f) => used.has(f)));
  const copies = new Map([...doc.copies].filter(([f]) => used.has(f)));
  return pictures.size === doc.pictures.size && builtin.size === doc.builtin.size && copies.size === doc.copies.size
    ? doc
    : { ...doc, pictures, builtin, copies };
}

/** The picture `from` copied under a free name like `stem` with its extension: the name, and the document holding it. */
function copyOf(doc: SkinDoc, from: string, stem: string): { readonly file: string; readonly doc: SkinDoc } {
  const dot = from.lastIndexOf(".");
  const file = pictureFile(doc, `${stem}${dot > 0 ? from.slice(dot) : ""}`);
  const fresh = doc.pictures.get(from);
  const pictures = new Map(doc.pictures);
  const copies = new Map(doc.copies);
  // a new picture's bytes are at hand, so the copy is one more new picture; a skin file's are copied by the core
  if (fresh !== undefined) pictures.set(file, fresh);
  else copies.set(file, doc.copies.get(from) ?? from);
  const builtin = doc.builtin.has(from) ? new Set([...doc.builtin, file]) : doc.builtin;
  return { file, doc: { ...doc, pictures, copies, builtin } };
}

/** The view `v` given its own pictures: copies of its picture's bytes and of its lights', under free names
 *  (`<look>-<side>.<ext>`, `<look>-<side>-<light>-lit.<ext>`); its original and cutout stay with the picture it
 *  copies. */
function ownPicture(doc: SkinDoc, lookId: string, v: Skin5View): { readonly view: Skin5View; readonly doc: SkinDoc } {
  const poses = posesOf(v);
  const stem = `${lookId}-${v.side}${poses.length === 0 ? "" : `-${poses.join("-")}`}`;
  const { original: _original, cutout: _cutout, ...picture } = v.picture;
  const own = copyOf(doc, picture.file, stem);
  let next = own.doc;
  const lights = v.lights?.map((l) => {
    if (l.lit === undefined) return l;
    const lit = copyOf(next, l.lit.file, `${stem}-${l.light}-lit`);
    next = lit.doc;
    return { ...l, lit: { ...l.lit, file: lit.file } };
  });
  const view: Skin5View = {
    ...v,
    picture: { ...picture, file: own.file },
    ...(lights === undefined ? {} : { lights }),
  };
  return { view, doc: next };
}

function viewOf(slot: ViewSlot, p: PictureIn, file: string, scale?: number): Skin5View {
  return {
    side: slot.side,
    ...poseField(slot.pose),
    picture: {
      file,
      credit: p.credit,
      ...(p.terms === undefined || p.terms.trim() === "" ? {} : { terms: p.terms }),
      ...(p.licence === undefined || p.licence.trim() === "" ? {} : { licence: p.licence.trim() }),
      ...(p.sources === undefined || p.sources.length === 0 ? {} : { sources: p.sources.map((s) => ({ ...s })) }),
    },
    frame: [0, 0, p.picture.size[0], p.picture.size[1]],
    ...(scale === undefined ? {} : { scale }),
  };
}

function pictureRefusal(p: PictureIn): string | null {
  return p.credit.trim() === "" ? "Every picture needs a credit: whose it is." : null;
}

function filed(doc: SkinDoc, p: PictureIn): { readonly file: string; readonly pictures: Map<string, NewPicture> } {
  const file = pictureFile(doc, p.file, p.picture.format);
  const pictures = new Map(doc.pictures);
  pictures.set(file, p.picture);
  return { file, pictures };
}

/** Why `title` is no look's title, in words. */
function titleRefusal(title: string): string | null {
  if (title.trim() === "") return "A look needs a title.";
  if (/[\r\n]/.test(title)) return "A look's title is one line.";
  if (title.trim().length > LIMITS.lookTitle)
    return `A look's title is ${String(LIMITS.lookTitle)} characters at most.`;
  return null;
}

/** A look title from `title` no other look has (`Blue copy`, `Blue copy 2`…), 40 characters at most. */
function freeTitle(doc: SkinDoc, title: string): string {
  const taken = new Set(doc.manifest.looks.map((l) => l.title));
  for (let k = 1; ; k++) {
    const tail = k === 1 ? "" : ` ${String(k)}`;
    const t = `${title.slice(0, LIMITS.lookTitle - tail.length).trimEnd()}${tail}`;
    if (!taken.has(t)) return t;
  }
}

/** Why no look can be added, in words. */
function addLookRefusal(doc: SkinDoc): string | null {
  return doc.manifest.looks.length >= LIMITS.looks ? `A skin holds ${String(LIMITS.looks)} looks at most.` : null;
}

/** The phones a skin fits once it has a picture look: its own, else `fits` where it fits every phone; or why not. */
function fitsWithPicture(doc: SkinDoc, fits: readonly string[] | undefined): readonly string[] | { refused: string } {
  if (!doc.manifest.fits.includes("*")) return doc.manifest.fits;
  if (fits === undefined || fits.length === 0) {
    return { refused: "A skin with a picture look needs the phones it fits: add them first." };
  }
  if (fits.length > 16) return { refused: "A skin fits 16 phones at most." };
  const bad = fits.find((f) => !/^[A-Z0-9]+(-[A-Z0-9]+)*$/.test(f));
  return bad === undefined ? fits : { refused: `${bad} is not a type designator, e.g. RH-20.` }; // not-a-model-name: an example of the form
}

function outlineLists(lists: readonly ListKind[]): OutlineKind[] {
  return lists.filter((l): l is OutlineKind => l !== "frame");
}

/** A new view's scale on a phone with several poses: the one asked, else its look's other views'. */
function scaleFor(doc: SkinDoc, look: number, poses: readonly string[], scale?: number): number | undefined {
  if (scale !== undefined || poses.length === 0) return scale;
  const l = doc.manifest.looks[look];
  return l?.kind === "picture" ? l.views.find((v) => v.scale !== undefined)?.scale : undefined;
}

// ---- looks ----

/** A picture look added after the others: its title, its id (from the title where none is given), its front's
 *  picture (with pose and scale where the phone has several), the phones it fits (asked where the skin fits `*`),
 *  and outlines copied into its front. */
export function addPictureLook(
  doc: SkinDoc,
  a: {
    readonly title: string;
    readonly id?: string;
    readonly front: PictureIn;
    readonly fits?: readonly string[];
    readonly copy?: CopySpec;
    readonly pose?: string | readonly string[];
    readonly scale?: number;
    readonly poses?: readonly string[];
  },
): OpResult {
  const poses = a.poses ?? posesOfDoc(doc);
  const why =
    addLookRefusal(doc) ??
    titleRefusal(a.title) ??
    (a.id === undefined ? null : lookIdRefusal(doc, -1, a.id)) ??
    pictureRefusal(a.front) ??
    poseRefusal(poses, a.pose, a.scale);
  if (why !== null) return no(why);
  const fits = fitsWithPicture(doc, a.fits);
  if ("refused" in fits) return fits;
  const title = a.title.trim();
  const at = doc.manifest.looks.length;
  const { file, pictures } = filed(doc, a.front);
  const look: Skin5PictureLook = {
    kind: "picture",
    id: a.id ?? lookIdFrom(doc, title),
    title,
    views: [viewOf({ side: "front", ...(a.pose === undefined ? {} : { pose: a.pose }) }, a.front, file, a.scale)],
  };
  let next: SkinDoc = {
    ...withManifest(doc, { ...doc.manifest, fits: [...fits], looks: [...doc.manifest.looks, look] }),
    pictures,
  };
  const front = { look: at, view: 0 };
  let said = `Look ${title} added, a picture look with its front.`;
  if (a.copy !== undefined) {
    const copied = copyInto(next, a.copy.from, front, outlineLists(a.copy.lists), a.copy.mode);
    if (!("refused" in copied)) {
      next = copied.doc;
      said += ` Its outlines were copied from ${viewWords(doc, a.copy.from)}: check them on the new picture.`;
    }
  }
  return { doc: next, step: `add the look ${title}`, said, show: front, node: { kind: "look", look: at } };
}

/** A look added after `from`, like it, with copies of its pictures; also a look's *Duplicate* (Ctrl+D). */
export function addLookLike(doc: SkinDoc, from: number): OpResult {
  const why = addLookRefusal(doc);
  if (why !== null) return no(why);
  const l = doc.manifest.looks[from];
  if (l === undefined) return no("There is no such look.");
  const title = freeTitle(doc, `${l.title} copy`);
  const id = lookIdFrom(doc, `${l.id}-copy`);
  let next = doc;
  let copy: Skin5Look = { ...structuredClone(l), id, title };
  if (copy.kind === "picture") {
    const views: Skin5View[] = [];
    for (const v of copy.views) {
      const own = ownPicture(next, id, v);
      views.push(own.view);
      next = own.doc;
    }
    copy = { ...copy, views };
  }
  const looks = [...doc.manifest.looks];
  looks.splice(from + 1, 0, copy);
  return {
    doc: withLooks(next, looks),
    step: `add the look ${title}, like ${l.title}`,
    said:
      copy.kind === "picture"
        ? `Look ${title} added (like ${l.title}); replace its copied pictures from each view.`
        : `Look ${title} added, like ${l.title}.`,
    show: { look: from + 1, view: 0 },
    node: { kind: "look", look: from + 1 },
  };
}

export function addGenericLook(doc: SkinDoc, a: { readonly title?: string } = {}): OpResult {
  const title = (a.title ?? "Generic").trim();
  const why = addLookRefusal(doc) ?? titleRefusal(title);
  if (why !== null) return no(why);
  const look: Skin5GenericLook = { kind: "generic", id: lookIdFrom(doc, title), title, colours: {} };
  const at = doc.manifest.looks.length;
  return {
    doc: withLooks(doc, [...doc.manifest.looks, look]),
    step: title === "Generic" ? "add a generic look" : `add the generic look ${title}`,
    said:
      title === "Generic"
        ? "Generic look added: drawn from the app's colours until you set its own."
        : `Generic look ${title} added: drawn from the app's colours until you set its own.`,
    // shown, like a look added any other way
    show: { look: at, view: 0 },
    node: { kind: "look", look: at },
  };
}

export function renameLook(doc: SkinDoc, look: number, title: string): OpResult {
  const l = doc.manifest.looks[look];
  if (l === undefined) return no("There is no such look.");
  const why = titleRefusal(title);
  if (why !== null) return no(why);
  const t = title.trim();
  if (t === l.title) return no(`${l.title} is its title already.`);
  return {
    doc: setField(doc, ["looks", look, "title"], t),
    step: `rename the look ${l.title} to ${t}`,
    said: `${l.title} renamed ${t}`,
    node: { kind: "look", look },
  };
}

export function setLookId(doc: SkinDoc, look: number, id: string): OpResult {
  const l = doc.manifest.looks[look];
  if (l === undefined) return no("There is no such look.");
  const why = lookIdRefusal(doc, look, id);
  if (why !== null) return no(why);
  if (id === l.id) return no(`${l.title}'s id is ${id} already.`);
  return {
    doc: setField(doc, ["looks", look, "id"], id),
    step: `change ${l.title}'s id to ${id}`,
    said: `${l.title}'s id is ${id} now`,
    node: { kind: "look", look },
  };
}

/** The look `look`'s swatch, `#rrggbb` (null: none). */
export function setLookSwatch(doc: SkinDoc, look: number, swatch: string | null): OpResult {
  const l = doc.manifest.looks[look];
  if (l === undefined) return no("There is no such look.");
  if (swatch !== null) {
    const why = colourRefusal(swatch);
    if (why !== null) return no(why);
  }
  const value = swatch?.toLowerCase();
  if (value === l.swatch) return no(`${l.title}'s swatch is that already.`);
  return {
    doc: setField(doc, ["looks", look, "swatch"], value),
    step: value === undefined ? `remove ${l.title}'s swatch` : `set ${l.title}'s swatch`,
    said: value === undefined ? `${l.title} has no swatch now` : `${l.title}'s swatch is ${value} now`,
    node: { kind: "look", look },
  };
}

/** The face's parts the look `look` shows worn (none: the field dropped). */
export function setLookWears(doc: SkinDoc, look: number, wears: readonly string[]): OpResult {
  const l = doc.manifest.looks[look];
  if (l === undefined) return no("There is no such look.");
  if (l.kind === "generic") return no("A generic look wears nothing: its colours draw the phone.");
  const list = [...new Set(wears.map((w) => w.trim()).filter((w) => w !== ""))];
  return {
    doc: setField(doc, ["looks", look, "wears"], list.length === 0 ? undefined : list),
    step: `change what ${l.title} wears`,
    said: list.length === 0 ? `${l.title} wears nothing now` : `${l.title} wears ${listWords(list)} now`,
    node: { kind: "look", look },
  };
}

export function setLookColour(doc: SkinDoc, look: number, name: keyof Skin5Colours, value: string | null): OpResult {
  const l = doc.manifest.looks[look];
  if (l === undefined) return no("There is no such look.");
  if (l.kind !== "generic") return no("Only a generic look has colours.");
  if (value !== null) {
    const why = colourRefusal(value);
    if (why !== null) return no(why);
  }
  const v = value?.toLowerCase();
  // the colour as its field is labelled
  const words = `${LOOK_COLOURS[name].words} colour`;
  return {
    doc: setField(doc, ["looks", look, "colours", name], v),
    step: `set ${l.title}'s ${words}`,
    said: v === undefined ? `${l.title}'s ${words} is the app's own now` : `${l.title}'s ${words} is ${v} now`,
    node: { kind: "look", look },
  };
}

/** The look `look` made generic (its views deleted) or a picture look (`front`, with `a.pose` and `a.scale` where
 *  needed; its colours deleted). A model look cannot be made: the app does not draw them. */
export function changeLookKind(
  doc: SkinDoc,
  look: number,
  to: "picture" | "generic",
  front?: PictureIn,
  a: {
    readonly pose?: string | readonly string[];
    readonly scale?: number;
    readonly fits?: readonly string[];
    readonly poses?: readonly string[];
  } = {},
): OpResult {
  const l = doc.manifest.looks[look];
  if (l === undefined) return no("There is no such look.");
  if (l.kind === to) return no(`${l.title} is ${article(to)} look already.`);
  const swatch = l.swatch === undefined ? {} : { swatch: l.swatch };
  if (to === "generic") {
    const generic: Skin5GenericLook = { kind: "generic", id: l.id, title: l.title, ...swatch, colours: {} };
    const went =
      l.kind === "picture"
        ? l.views.length === 1
          ? "its view and outlines were deleted"
          : `its ${String(l.views.length)} views and their outlines were deleted`
        : "its model was deleted";
    return {
      doc: pruned(
        withLooks(
          doc,
          doc.manifest.looks.map((x, i) => (i === look ? generic : x)),
        ),
      ),
      step: `make ${l.title} a generic look`,
      said: `${l.title} is a generic look now: ${went}.`,
      show: { look, view: 0 },
      node: { kind: "look", look },
    };
  }
  if (front === undefined) return no("A picture look starts with its front: choose its picture.");
  const why = pictureRefusal(front) ?? poseRefusal(a.poses ?? posesOfDoc(doc), a.pose, a.scale);
  if (why !== null) return no(why);
  const fits = fitsWithPicture(doc, a.fits);
  if ("refused" in fits) return fits;
  const { file, pictures } = filed(doc, front);
  const picture: Skin5PictureLook = {
    kind: "picture",
    id: l.id,
    title: l.title,
    ...swatch,
    ...(l.kind === "model" && l.wears !== undefined ? { wears: l.wears } : {}),
    views: [viewOf({ side: "front", ...(a.pose === undefined ? {} : { pose: a.pose }) }, front, file, a.scale)],
  };
  const looks = doc.manifest.looks.map((x, i) => (i === look ? picture : x));
  const next: SkinDoc = { ...withManifest(doc, { ...doc.manifest, fits: [...fits], looks }), pictures };
  return {
    doc: pruned(next),
    step: `make ${l.title} a picture look`,
    said: `${l.title} is a picture look now, with its front.`,
    show: { look, view: 0 },
    node: { kind: "look", look },
  };
}

/** The look `look` deleted (refused for the only look). */
export function deleteLook(doc: SkinDoc, look: number): OpResult {
  const l = doc.manifest.looks[look];
  if (l === undefined) return no("There is no such look.");
  if (doc.manifest.looks.length <= 1) return no("A skin needs at least one look.");
  const looks = doc.manifest.looks.filter((_, i) => i !== look);
  const at = Math.min(look, looks.length - 1);
  return {
    doc: pruned(withLooks(doc, looks)),
    step: `delete the look ${l.title}`,
    said: `${l.title} deleted. Undo brings it back.`,
    show: { look: at, view: 0 },
    node: { kind: "look", look: at },
  };
}

export function moveLook(doc: SkinDoc, look: number, to: number): OpResult {
  const n = doc.manifest.looks.length;
  const l = doc.manifest.looks[look];
  if (l === undefined) return no("There is no such look.");
  if (!Number.isInteger(to) || to < 0 || to >= n)
    return no(`There is no place ${String(to + 1)} among ${count(n, "look")}.`);
  if (to === look) return no(`${l.title} is there already.`);
  const looks = [...doc.manifest.looks];
  looks.splice(look, 1);
  looks.splice(to, 0, l);
  const way = to < look ? "up" : "down";
  return {
    doc: withLooks(doc, looks),
    step: Math.abs(to - look) === 1 ? `move ${l.title} ${way}` : `move ${l.title} to place ${String(to + 1)}`,
    said: `${l.title} moved ${way}: ${ordinal(to + 1)} of ${count(n, "look")}`,
    show: { look: to, view: 0 },
    node: { kind: "look", look: to },
  };
}

// ---- views ----

/** The picture look `look`, where it is one. */
function pictureLookAt(doc: SkinDoc, look: number): Skin5PictureLook | undefined {
  const l = doc.manifest.looks[look];
  return l?.kind === "picture" ? l : undefined;
}

function onSlot(v: Pick<Skin5View, "side" | "pose">, s: ViewSlot): boolean {
  const a = [...posesOf(v)].sort().join("+");
  const b = [...new Set(posesIn(s.pose))].sort().join("+");
  return v.side === s.side && a === b;
}

function slotRefusal(doc: SkinDoc, look: number, slot: ViewSlot, except?: number): string | null {
  const l = pictureLookAt(doc, look);
  if (l === undefined) return "Only a picture look has views.";
  if (!SIDES.includes(slot.side)) return `A view's side is one of ${listWords(SIDES)}.`;
  return l.views.some((v, i) => i !== except && onSlot(v, slot))
    ? `${l.title} has ${article(slotWords(slot))} view already.`
    : null;
}

/** The sides and poses the look `look` lacks, as a new view could take. */
export function freeSlotsOf(doc: SkinDoc, look: number, poses: readonly string[]): readonly ViewSlot[] {
  const l = pictureLookAt(doc, look);
  if (l === undefined || l.views.length >= LIMITS.views) return [];
  const slots: ViewSlot[] =
    poses.length === 0
      ? SIDES.map((side) => ({ side }))
      : SIDES.flatMap((side) => poses.map((pose) => ({ side, pose })));
  return slots.filter((s) => slotRefusal(doc, look, s) === null);
}

/** A view added to the picture look `look`: side and pose, picture, scale (required on a phone with several poses)
 *  and copied outlines. */
export function addView(
  doc: SkinDoc,
  look: number,
  a: {
    readonly slot: ViewSlot;
    readonly picture: PictureIn;
    readonly scale?: number;
    readonly copy?: CopySpec;
    readonly poses: readonly string[];
  },
): OpResult {
  const l = pictureLookAt(doc, look);
  if (l === undefined) return no("Only a picture look has views.");
  if (l.views.length >= LIMITS.views) return no(`A picture look holds ${String(LIMITS.views)} views at most.`);
  const scale = scaleFor(doc, look, a.poses, a.scale);
  const why = poseRefusal(a.poses, a.slot.pose, scale) ?? slotRefusal(doc, look, a.slot) ?? pictureRefusal(a.picture);
  if (why !== null) return no(why);
  const { file, pictures } = filed(doc, a.picture);
  const ref = { look, view: l.views.length };
  let next: SkinDoc = {
    ...setField(doc, ["looks", look, "views", l.views.length], viewOf(a.slot, a.picture, file, scale)),
    pictures,
  };
  const words = `${l.title}'s ${slotWords(a.slot)}`;
  let said = `${words} added: place its outlines from the structure.`;
  if (a.copy !== undefined) {
    const copied = copyInto(next, a.copy.from, ref, outlineLists(a.copy.lists), a.copy.mode);
    if (!("refused" in copied)) {
      next = copied.doc;
      said = `${words} added. Its outlines were copied from ${viewWords(doc, a.copy.from)}: check them on the new picture.`;
    }
  }
  return { doc: next, step: `add ${words} view`, said, show: ref, node: { kind: "view", ...ref } };
}

/** Whether the view `ref` is its look's only front. */
function onlyFront(doc: SkinDoc, ref: ViewRef): boolean {
  const l = pictureLookAt(doc, ref.look);
  const v = l?.views[ref.view];
  return v?.side === "front" && (l?.views.filter((w) => w.side === "front").length ?? 0) <= 1;
}

/** The front's refusal. */
const KEEPS_FRONT = "A picture look needs a front view: add another front first.";

/** The view `ref` given another side or pose (refused where the look has it, or where it would remove the last
 *  front). */
export function setViewSlot(doc: SkinDoc, ref: ViewRef, slot: ViewSlot): OpResult {
  const l = pictureLookAt(doc, ref.look);
  const v = l?.views[ref.view];
  if (l === undefined || v === undefined) return no("There is no such view.");
  if (onSlot(v, slot)) return no(`${l.title}'s ${slotWords(v)} is that view already.`);
  if (slot.side !== "front" && onlyFront(doc, ref)) return no(KEEPS_FRONT);
  const posed = posesOfDoc(doc).length > 0;
  if (posed && posesIn(slot.pose).length === 0) {
    return no("On a phone with several poses every view needs a pose and a scale.");
  }
  if (!posed && posesIn(slot.pose).length > 0) return no("On a phone with one pose no view has a pose.");
  const why = slotRefusal(doc, ref.look, slot, ref.view);
  if (why !== null) return no(why);
  const move = (v.moves ?? []).find((m) => posesIn(slot.pose).includes(m.to));
  if (move !== undefined) {
    return no(`Its move to ${move.to} would lead to a pose the view shows: change or delete the move first.`);
  }
  const at = ["looks", ref.look, "views", ref.view] as const;
  const next = setField(setField(doc, [...at, "side"], slot.side), [...at, "pose"], poseField(slot.pose).pose);
  const words = `${l.title}'s ${slotWords(v)}`;
  return {
    doc: next,
    step: `make ${words} its ${slotWords(slot)} view`,
    said: `${words} is its ${slotWords(slot)} view now`,
    node: { kind: "view", ...ref },
  };
}

/** The view `ref` deleted (refused for a look's only view and its last front). */
export function deleteView(doc: SkinDoc, ref: ViewRef): OpResult {
  const l = pictureLookAt(doc, ref.look);
  const v = l?.views[ref.view];
  if (l === undefined || v === undefined) return no("There is no such view.");
  if (onlyFront(doc, ref)) return no(KEEPS_FRONT);
  const words = `${l.title}'s ${slotWords(v)}`;
  const views = l.views.filter((_, i) => i !== ref.view);
  const at = { look: ref.look, view: Math.min(ref.view, views.length - 1) };
  return {
    doc: pruned(setField(doc, ["looks", ref.look, "views"], views)),
    step: `delete ${words}`,
    said: `${words} deleted. Undo brings it back.`,
    show: at,
    node: { kind: "view", ...at },
  };
}

/** Outlines copied into the view `to` (`CopySpec`). */
export function copyOutlines(doc: SkinDoc, to: ViewRef, spec: CopySpec): OpResult {
  const lists = outlineLists(spec.lists);
  if (lists.length === 0) return no("Choose the lists to copy: screens, keys, caps, lights or moves.");
  const r = copyInto(doc, spec.from, to, lists, spec.mode);
  return "refused" in r ? r : { ...r, node: { kind: "view", ...to } };
}

/** A copy of the view `ref` (picture and outlines) added on the free slot `slot`. */
export function duplicateView(doc: SkinDoc, ref: ViewRef, slot: ViewSlot): OpResult {
  const l = pictureLookAt(doc, ref.look);
  const v = l?.views[ref.view];
  if (l === undefined || v === undefined) return no("There is no such view.");
  if (l.views.length >= LIMITS.views) return no(`A picture look holds ${String(LIMITS.views)} views at most.`);
  const why = slotRefusal(doc, ref.look, slot);
  if (why !== null) return no(why);
  const { pose: _pose, ...rest } = structuredClone(v);
  // its own picture: a copy of the view's
  const own = ownPicture(doc, l.id, { ...rest, side: slot.side, ...poseField(slot.pose ?? v.pose) });
  const copy = own.view;
  const at = { look: ref.look, view: l.views.length };
  const words = `${l.title}'s ${slotWords(v)}`;
  return {
    doc: setField(own.doc, ["looks", ref.look, "views", l.views.length], copy),
    step: `duplicate ${words} as its ${slotWords(copy)}`,
    said: `${words} duplicated as its ${slotWords(copy)}, with a copy of its picture: replace it from the view.`,
    show: at,
    node: { kind: "view", ...at },
  };
}

// ---- shapes ----

function itemOf(doc: SkinDoc, ref: ShapeRef): Record<string, unknown> | undefined {
  const v = viewAt(doc, ref);
  if (v === undefined) return undefined;
  const lists: Partial<Record<ShapeRef["kind"], readonly unknown[] | undefined>> = {
    key: v.keys,
    cap: v.caps,
    light: v.lights,
    move: v.moves,
    screen: v.screens,
  };
  const item = lists[ref.kind]?.[ref.index];
  return typeof item === "object" && item !== null ? (item as Record<string, unknown>) : undefined;
}

/** The field a shape is named by. */
const NAME_FIELD: Partial<Record<ShapeRef["kind"], string>> = {
  key: "key",
  light: "light",
  screen: "display",
  move: "to",
};

/** A shape given another of the phone's names; refused where its list places that name already, and for a cap (its
 *  keys are set in its properties). */
export function renameShape(doc: SkinDoc, ref: ShapeRef, name: string): OpResult {
  if (ref.kind === "cap") return no("A cap is named by its keys: change them in its properties.");
  const v = viewAt(doc, ref);
  const field = NAME_FIELD[ref.kind];
  const item = itemOf(doc, ref);
  if (v === undefined || field === undefined || item === undefined) return no("That shape has no name to change.");
  const n = name.trim();
  if (n === "") return no("A shape is named by the phone's names.");
  const was = String(item[field]);
  if (was === n) return no(`It is ${ref.kind} ${n} already.`);
  if (ref.kind === "key" && (v.keys ?? []).some((k, i) => i !== ref.index && k.key === n)) {
    return no(`${n} is placed already: delete it first.`);
  }
  if (ref.kind === "screen" && (v.screens ?? []).some((s, i) => i !== ref.index && s.display === n)) {
    return no(`The display ${n} is placed already: delete it first.`);
  }
  if (ref.kind === "move" && posesOf(v).includes(n)) {
    return no(`This view shows ${n}: a move leads to a pose it does not show.`);
  }
  const next = setField(doc, ["looks", ref.look, "views", ref.view, `${ref.kind}s`, ref.index, field], n);
  // the shape as its list names it ("key 1", "move to closed"), as a look's rename names the look
  if (ref.kind === "move") {
    return { doc: next, step: `make move to ${was} lead to ${n}`, said: `The move leads to ${n} now` };
  }
  const old = `${ref.kind} ${was}`;
  return {
    doc: next,
    step: `rename ${old} to ${n}`,
    said: `${old.charAt(0).toUpperCase()}${old.slice(1)} is ${ref.kind} ${n} now`,
  };
}

/** A screen turned: 0, 90, 180 or 270 degrees (0 left out). */
export function turnScreen(doc: SkinDoc, ref: ShapeRef, degrees: number): OpResult {
  const item = ref.kind === "screen" ? itemOf(doc, ref) : undefined;
  if (item === undefined) return no("Only a screen turns.");
  if (![0, 90, 180, 270].includes(degrees)) return no("A screen turns 0, 90, 180 or 270 degrees.");
  const was = typeof item.rotate === "number" ? item.rotate : 0;
  if (was === degrees) return no(`It is turned ${String(degrees)}° already.`);
  const display = String(item.display);
  return {
    doc: setField(
      doc,
      ["looks", ref.look, "views", ref.view, "screens", ref.index, "rotate"],
      degrees === 0 ? undefined : degrees,
    ),
    step: `turn screen ${display} ${String(degrees)}°`,
    said: `Screen ${display} turned ${String(degrees)}°`,
  };
}

export function setCapKeys(doc: SkinDoc, ref: ShapeRef, keys: readonly string[]): OpResult {
  const v = viewAt(doc, ref);
  if (ref.kind !== "cap" || v === undefined || itemOf(doc, ref) === undefined) return no("Only a cap carries keys.");
  const list = [...new Set(keys.map((k) => k.trim()).filter((k) => k !== ""))];
  if (list.length < 2) return no("A cap carries two keys or more.");
  const placed = new Set((v.keys ?? []).map((k) => k.key));
  const missing = list.find((k) => !placed.has(k));
  if (missing !== undefined) return no(`${missing} is no key of this view: place it first.`);
  return {
    doc: setField(doc, ["looks", ref.look, "views", ref.view, "caps", ref.index, "keys"], list),
    step: "change the cap's keys",
    said: `The cap carries ${listWords(list)} now`,
  };
}

/** A cap's hole deleted. */
export function removeCapHole(doc: SkinDoc, ref: ShapeRef): OpResult {
  const item = ref.kind === "cap" ? itemOf(doc, ref) : undefined;
  if (item === undefined) return no("Only a cap has a hole.");
  if (item.hole === undefined) return no("The cap has no hole.");
  return {
    doc: setField(doc, ["looks", ref.look, "views", ref.view, "caps", ref.index, "hole"], undefined),
    step: "delete the cap's hole",
    said: "The cap's hole deleted",
  };
}

// ---- what is deleted ----

function outlinesIn(v: Skin5View): number {
  return (
    (v.screens?.length ?? 0) +
    (v.keys?.length ?? 0) +
    (v.caps?.length ?? 0) +
    (v.lights?.length ?? 0) +
    (v.moves?.length ?? 0)
  );
}

function picturesOnly(doc: SkinDoc, views: readonly Skin5View[]): number {
  const gone = new Set(views.flatMap(pictureFiles));
  for (const l of doc.manifest.looks) {
    if (l.kind !== "picture") continue;
    for (const v of l.views) if (!views.includes(v)) for (const f of pictureFiles(v)) gone.delete(f);
  }
  return gone.size;
}

/** What deleting the look `look` takes with it. */
export function lookLoss(doc: SkinDoc, look: number): Loss {
  const l = doc.manifest.looks[look];
  const views = l?.kind === "picture" ? l.views : [];
  return {
    views: views.length,
    outlines: views.reduce((n, v) => n + outlinesIn(v), 0),
    pictures: picturesOnly(doc, views),
  };
}

/** What deleting the view `ref` takes with it. */
export function viewLoss(doc: SkinDoc, ref: ViewRef): Loss {
  const l = doc.manifest.looks[ref.look];
  const v = l?.kind === "picture" ? l.views[ref.view] : undefined;
  return v === undefined
    ? { views: 0, outlines: 0, pictures: 0 }
    : { views: 1, outlines: outlinesIn(v), pictures: picturesOnly(doc, [v]) };
}

/** What changing the look's kind to `to` would delete: a picture look's views; nothing placed for a generic look
 *  made a picture look. */
export function kindLoss(doc: SkinDoc, look: number, to: "picture" | "generic"): Loss {
  const l = doc.manifest.looks[look];
  return l?.kind === "picture" && to === "generic" ? lookLoss(doc, look) : { views: 0, outlines: 0, pictures: 0 };
}

export function losesWork(l: Loss): boolean {
  return l.outlines > 0 || l.pictures > 0;
}
