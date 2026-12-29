// SPDX-License-Identifier: MPL-2.0
// The presenter: the page's one interface to a skin of any kind: its views and what each places, the scene laid out at
// a scale (`./scene.ts`) and what is under a point. Two kinds: picture looks (`./photoPresenter.ts`) and Generic
// (`./genericPresenter.ts`), both held to one contract test (`./presenter.contract.test.tsx`). Drawing an item is the
// page's (`features/phone/face/Item.tsx`), so the store and menus read a presenter with no component in the way; the
// stage and the rest read only the scene. Which skin and views show is `./shown.ts`'s `shownSkin` and `./views.ts`'s
// `shownViews`.

import type { Face, Skin, SkinKind, SkinSide } from "../../core/types";
import type { SteadyStatus } from "../status/pulse";
import { SIDES, type Hit, type Scene } from "./scene";

/** A view as the presenter offers it: its id, its side and its button's word, the poses it is shown in, and what it
 *  places — by their indexes in the face's lists. */
export interface PresentedView {
  id: string;
  side: SkinSide;
  title: string;
  /** The poses it is shown in (indexes into `Face.poses`); empty: every pose. */
  poses: number[];
  /** The displays it places. */
  displays: number[];
  /** The keys it places. */
  keys: number[];
  /** The poses its moves lead to. */
  moves: number[];
}

/** Where and how the scene is laid out: the pose shown, the views shown in it, the screen's scale (device pixels a
 *  phone pixel) and the page's device pixels a CSS pixel. */
interface LayoutAt {
  pose: number;
  views: readonly string[];
  scale: number;
  dpr: number;
  /** The drawn phone's corners, the theme's (`features/phone/face/corner.ts`): 1 the default's, where not given; a
   *  photo has its own. */
  corner?: number;
}

/** What an item's drawing is given: its presenter, the face, the scene and the item's index in it, the status. */
export interface ItemProps {
  presenter: Presenter;
  scene: Scene;
  index: number;
  status: SteadyStatus;
}

/** The page's one interface to a skin. */
export interface Presenter {
  readonly kind: SkinKind;
  /** The skin shown (`Face.skins`' entry), or null: the page's own Generic, for a face that lists none. */
  readonly skin: Skin | null;
  readonly face: Face;
  /** Its views in a pose (an index into `Face.poses`; 0 for a phone of one pose), in the sides' order. */
  views(pose: number): PresentedView[];
  /** The views shown in a pose by default: its first front (the phone's own choice is its options' `views`,
   *  `./views.ts`). */
  shown(pose: number): string[];
  /** The scene of `at.views` in `at.pose` (a view not of that pose is not laid out). */
  layout(at: LayoutAt): Scene;
  /** The phone's physical scale in that scene at scale 1: device pixels a millimetre of the phone (the scene grows
   *  with its scale: at scale N it is N times this); null where the skin has no measured size — its real size
   *  (`./size.ts`) cannot be shown. */
  perMm(at: Pick<LayoutAt, "pose" | "views">): number | null;
  /** What is under a point of the scene, CSS pixels: a key, a move, or null. */
  hit(scene: Scene, x: number, y: number): Hit | null;
}

export { SIDES };

/** Views in the sides' order, those of a side in their own. */
export function bySide<T extends { side: SkinSide }>(views: readonly T[]): T[] {
  return [...views].sort((a, b) => SIDES.indexOf(a.side) - SIDES.indexOf(b.side));
}

/** The keys the views shown in a pose place: what is not among them, of the keys the pose reaches, is the menu's
 *  (*Other keys*). */
export function placedKeys(p: Presenter, pose: number, shown: readonly string[]): Set<number> {
  const out = new Set<number>();
  for (const v of p.views(pose)) if (shown.includes(v.id)) for (const k of v.keys) out.add(k);
  return out;
}

/** The keys a pose reaches (all of them on a phone of one pose). */
export function reachedKeys(face: Pick<Face, "names" | "poses">, pose: number): Set<number> {
  const p = face.poses[pose];
  return new Set(p ? p.keys : face.names.map((_, i) => i));
}
