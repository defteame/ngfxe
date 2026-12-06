// SPDX-License-Identifier: MPL-2.0
// The skin's structure as the Structure panel shows it, read from the document alone: the skin part (the skin, its
// looks, a picture look's views) and the view part (the shown view's frame, screens, keys, caps, lights and moves); the
// core's check lays the face's names and findings over it. Node ids (`nodeId`, `shapeNodeId`, `nameNodeId`: `package`,
// `look:1`, `view:1/0`, `list:1/0/key`, `shape:key:4`, `name:key:volup`) are the hooks rows are found by. The format's
// limits the panel keeps are here too (`LIMITS`, `lookIdRefusal`); the operations are `./structureOps.ts`'s.

import { SKIN5, type Skin5Look, type Skin5View } from "@ngfxe/core";

import { ID_FORM } from "../skin/library";
import type { ShapeKind, ShapeRef, SkinDoc, ViewRef } from "./document";
import { posesOf, viewName } from "./pictures";

/** A look's kind: a picture look (views of pictures), a generic one (colours) or a model (a 3D file the app does not
 *  draw). */
export type LookKind = Skin5Look["kind"];

/** A list of a view, as the view part shows it: its frame, its screens, keys, caps, lights and moves. */
export type ListKind = Exclude<ShapeKind, "hole">;

/** The view part's lists, in its order. */
export const LISTS: readonly ListKind[] = ["frame", "screen", "key", "cap", "light", "move"];

/** Each list's heading. */
export const LIST_WORDS: Readonly<Record<ListKind, string>> = {
  frame: "Frame",
  screen: "Screens",
  key: "Keys",
  cap: "Caps",
  light: "Lights",
  move: "Moves",
};

/** A node of the structure: the package, a look, a view of a picture look, a list of a view. A shape of the view
 *  shown is the session's selection's (`ShapeRef`), not a node of its own. */
export type NodeRef =
  | { readonly kind: "package" }
  | { readonly kind: "look"; readonly look: number }
  | { readonly kind: "view"; readonly look: number; readonly view: number }
  | { readonly kind: "list"; readonly look: number; readonly view: number; readonly list: ListKind };

/** A node's id on the page (`data-node`): `package`, `look:1`, `view:1/0`, `list:1/0/key`. */
export function nodeId(n: NodeRef): string {
  switch (n.kind) {
    case "package":
      return "package";
    case "look":
      return `look:${String(n.look)}`;
    case "view":
      return `view:${String(n.look)}/${String(n.view)}`;
    case "list":
      return `list:${String(n.look)}/${String(n.view)}/${n.list}`;
  }
}

/** A shape's row's id on the page: `shape:key:4` (the view shown's: its kind and index in its list). */
export function shapeNodeId(r: Pick<ShapeRef, "kind" | "index">): string {
  return `shape:${r.kind}:${String(r.index)}`;
}

/** A row's id for a name the view leaves out (the face's, with *Place*): `name:key:volup`. */
export function nameNodeId(list: ListKind, name: string): string {
  return `name:${list}:${name}`;
}

export function sameNode(a: NodeRef | null, b: NodeRef | null): boolean {
  return a !== null && b !== null && nodeId(a) === nodeId(b);
}

/** The list a shape of a kind is in (a hole the cutout cuts: the frame's, with the picture's making). */
export function listOf(kind: ShapeKind): ListKind {
  return kind === "hole" ? "frame" : kind;
}

/** A view of a picture look, as its row shows it: where it is, its side and poses, its name (`Open · Front`), and how
 *  many keys and shapes it places. */
export interface ViewNode {
  readonly ref: ViewRef;
  readonly side: Skin5View["side"];
  readonly poses: readonly string[];
  readonly words: string;
  readonly keys: number;
  readonly shapes: number;
}

/** A look, as its row shows it: its index, kind, id, title and swatch (null: none), its views (a picture look's; none
 *  for the others), and what it holds in words (`1 view`, `3 views`, `colours`, `3D model`). */
export interface LookNode {
  readonly look: number;
  readonly kind: LookKind;
  readonly id: string;
  readonly title: string;
  readonly swatch: string | null;
  readonly views: readonly ViewNode[];
  readonly holds: string;
}

/** The package, as its row shows it: its id, its title, the phones it fits, its looks. */
export interface PackageNode {
  readonly id: string;
  readonly title: string;
  readonly fits: readonly string[];
  readonly looks: readonly LookNode[];
}

/** How many shapes a view places, the frame left out. */
function shapesIn(v: Skin5View): number {
  return (
    (v.screens?.length ?? 0) +
    (v.keys?.length ?? 0) +
    (v.caps?.length ?? 0) +
    (v.lights?.length ?? 0) +
    (v.moves?.length ?? 0)
  );
}

/** A count in words: `1 view`, `3 views`. */
export function countWords(n: number, one: string, many: string): string {
  return `${String(n)} ${n === 1 ? one : many}`;
}

/** The package part of the document: the package, its looks in their order, each picture look's views
 *  in theirs. */
export function packageTreeOf(doc: SkinDoc): PackageNode {
  const m = doc.manifest;
  return {
    id: m.id,
    title: m.title,
    fits: m.fits,
    looks: m.looks.map((l, look): LookNode => {
      const views =
        l.kind === "picture"
          ? l.views.map((v, view): ViewNode => ({
              ref: { look, view },
              side: v.side,
              poses: posesOf(v),
              words: viewName(v),
              keys: v.keys?.length ?? 0,
              shapes: shapesIn(v),
            }))
          : [];
      return {
        look,
        kind: l.kind,
        id: l.id,
        title: l.title,
        swatch: l.swatch ?? null,
        views,
        holds:
          l.kind === "picture"
            ? countWords(views.length, "view", "views")
            : l.kind === "generic"
              ? "colours"
              : "3D model",
      };
    }),
  };
}

/** The format's limits the Structure panel keeps a person within (`docs/formats/skin.md`): looks a package holds,
 *  views a picture look holds, a look's id's and title's lengths. */
export const LIMITS = {
  looks: SKIN5.maxLooks,
  views: SKIN5.maxViews,
  lookId: SKIN5.maxLookId,
  lookTitle: SKIN5.maxLookTitle,
} as const;

/** Why `id` cannot be the id of the look at `look` in `doc` (null: it can): not of the form, too long, `generic`, or
 *  another look's. */
export function lookIdRefusal(doc: SkinDoc, look: number, id: string): string | null {
  if (!ID_FORM.test(id)) return "A look's id is lower-case letters and digits joined by hyphens.";
  if (id.length > LIMITS.lookId) return `A look's id is ${String(LIMITS.lookId)} letters at most.`;
  if (id === SKIN5.generic) return "The id generic is the built-in Generic skin's.";
  const other = doc.manifest.looks.findIndex((l, i) => i !== look && l.id === id);
  if (other >= 0) return `${doc.manifest.looks[other]?.title ?? "Another look"} has the id ${id} already.`;
  return null;
}

/** An id for a new look from its `title`, unique in `doc` (`grey`, `grey-2`; `look` where the title gives no word). */
export function lookIdFrom(doc: SkinDoc, title: string): string {
  const base =
    title
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, LIMITS.lookId - 3)
      .replace(/-+$/, "") || "look";
  const taken = new Set(doc.manifest.looks.map((l) => l.id));
  if (!taken.has(base) && base !== "generic") return base;
  for (let n = 2; ; n++) {
    const id = `${base}-${String(n)}`;
    if (!taken.has(id)) return id;
  }
}
