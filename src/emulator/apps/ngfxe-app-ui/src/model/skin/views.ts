// SPDX-License-Identifier: MPL-2.0
// Which views of the skin shown a phone shows: several at once, as tick boxes (the View menus' *Views*), the front
// first.
//
// **The views shown** are the phone's options' `views` (the ids ticked, kept with the phone) that the skin shown has in
// the pose and whose pictures loaded in this session; where none is left, the pose's default view, its first front. An
// id the skin lacks is kept and passed over: another skin with the same views, or the skin imported again, shows them
// again (what is shown never rewrites the saved ids). Ticking and unticking keep the others' ids; the last view shown
// cannot be unticked.

import type { Face, FacePose } from "../../core/types";
import type { PhoneOptions } from "../../core/types";
import { genericPresenter } from "./genericPresenter";
import { type PresentedView, type Presenter } from "./presenter";
import { presenterFor, presenterOf } from "./shown";

/** The views shown in a pose: `saved`'s that the presenter has there, less those whose pictures could
 *  not be loaded (`lost`), in the presenter's order; where none is left, the pose's default. */
export function shownViews(
  p: Presenter,
  pose: number,
  saved: readonly string[],
  lost: readonly string[] = [],
): string[] {
  const have = p
    .views(pose)
    .filter((v) => saved.includes(v.id) && !lost.includes(v.id))
    .map((v) => v.id);
  return have.length > 0 ? have : p.shown(pose);
}

/** The options' views once view `id` of the pose is ticked (`on`) or unticked: the pose's in the presenter's order —
 *  never none: the last one shown stays —, then every other id they held (another pose's, another skin's). */
export function ticked(
  p: Presenter,
  pose: number,
  saved: readonly string[],
  shown: readonly string[],
  id: string,
  on: boolean,
): string[] {
  const here = p.views(pose).map((v) => v.id);
  const next = on ? [...shown, id] : shown.filter((v) => v !== id);
  const mine = here.filter((v) => next.includes(v));
  if (mine.length === 0) return [...saved];
  return [...mine, ...saved.filter((v) => !here.includes(v))];
}

/** The options' views showing view `id` of the pose alone (*Only this view*: Alt with a click). */
export function only(p: Presenter, pose: number, saved: readonly string[], id: string): string[] {
  const here = p.views(pose).map((v) => v.id);
  return [id, ...saved.filter((v) => !here.includes(v))];
}

/** What the notices' live region says of the views shown: *Showing front and back*. */
export function showingWords(views: readonly Pick<PresentedView, "title">[]): string {
  const t = views.map((v) => v.title.toLowerCase());
  const list = t.length <= 1 ? (t[0] ?? "") : `${t.slice(0, -1).join(", ")} and ${t[t.length - 1] ?? ""}`;
  return `Showing ${list}`;
}

/** The skins a phone is offered, as presenters, in the face's order: those that can show it, and Generic — the page's
 *  own where the face lists none. */
export function offeredSkins(face: Face): Presenter[] {
  const out: Presenter[] = [];
  for (const s of face.skins) {
    const p = presenterOf(face, s);
    if (p) out.push(p);
  }
  if (!face.skins.some((s) => s.kind === "generic")) out.push(genericPresenter(face, null));
  return out;
}

/** What of a running phone says which views it shows: its face, its look (the photo shown), its options' skin and
 *  views, the views whose pictures could not be had, its pose (the store's `PhoneSession` is one). */
interface ShownPhone {
  face: Face;
  photo: boolean;
  options: Pick<PhoneOptions, "skin" | "views">;
  lostViews?: readonly string[];
  pose?: number;
}

/** The pose a phone is shown in: the one chosen (`PhoneSession.pose`) where its face has it, else its first (0, also
 *  for a phone of one pose). */
export function shownPose(phone: { face: Pick<Face, "poses">; pose?: number | undefined }): number {
  const p = phone.pose ?? 0;
  return Number.isInteger(p) && p >= 0 && p < phone.face.poses.length ? p : 0;
}

/** The id of the pose a phone is shown in, which a choice for the phone in it is kept under; none on a phone of one. */
export const poseId = (phone: { face: Pick<Face, "poses">; pose?: number | undefined }): string =>
  phone.face.poses[shownPose(phone)]?.id ?? "";

/** The computer's key that takes a phone's next pose, by its code, and as it is said. */
export const MOVE_KEY = "F8";

/** The poses of a phone that opens, by their ids (`Face.poses`), and what taking each is called. */
export const OPEN = "open";
const MOVES: Readonly<Record<string, string>> = { [OPEN]: "Open lid", closed: "Close lid" };
/** What it is that opens and closes, the word of the bar's one control for both. */
const LID = "Lid";

/** A pose's own name. */
const poseName = (pose: Pick<FacePose, "id" | "title">): string => (pose.title === "" ? pose.id : pose.title);

/** What a move to a pose does, in words (its button's name, its tooltip): *Open lid*, *Close lid*; of a pose with no word
 *  of its own, *Show it folded*. */
export function moveWords(pose: Pick<FacePose, "id" | "title">): string {
  return MOVES[pose.id] ?? `Show it ${poseName(pose).toLowerCase()}`;
}

/** What the notices' live region says of a pose taken: *The phone is open*. */
export function poseWords(pose: Pick<FacePose, "id" | "title">): string {
  return `The phone is ${poseName(pose).toLowerCase()}`;
}

/** The move one button takes from the pose shown. */
export interface NextMove {
  /** The pose it takes, its place in the face's and its id. */
  to: number;
  id: string;
  /** The button's word, *Lid* both ways, so it stays where it is and as wide; and what a press does (*Open lid*). */
  word: string;
  title: string;
}

/** The move a phone's button offers: to the first pose the one shown leads to (`FacePose.next`); null where it leads to
 *  none (a phone of one pose). */
export function nextMove(phone: { face: Pick<Face, "poses">; pose?: number | undefined }): NextMove | null {
  const { poses } = phone.face;
  const to = poses[shownPose(phone)]?.next[0];
  const pose = to === undefined ? undefined : poses[to];
  if (to === undefined || pose === undefined) return null;
  return { to, id: pose.id, word: pose.id in MOVES ? LID : poseName(pose), title: moveWords(pose) };
}

/** What waits for the phone's next position says so: that one is taken first (*Open lid first*). */
export function moveFirst(phone: { face: Pick<Face, "poses">; pose?: number | undefined }): string {
  const move = nextMove(phone);
  return move === null ? "Not in this position" : `${move.title} first`;
}

/** Whether a phone has a pose that its one button does not lead to from every other: the View menus then list them. */
export function posesListed(face: Pick<Face, "poses">): boolean {
  const { poses } = face;
  return poses.length > 2 || (poses.length === 2 && poses.some((p) => p.next[0] === undefined));
}

/** The skin shown, its pose, its views there and those shown — as the stage has them
 *  (`../../features/phone/PhoneView.tsx`), for the menus and the palette, which offer the panel's choices too. */
export function viewsOf(phone: ShownPhone): {
  presenter: Presenter;
  pose: number;
  views: PresentedView[];
  shown: string[];
} {
  const presenter = presenterFor(phone.face, phone.photo ? "photo" : "drawn", phone.options.skin);
  const pose = shownPose(phone);
  return {
    presenter,
    pose,
    views: presenter.views(pose),
    shown: shownViews(presenter, pose, phone.options.views, phone.lostViews ?? []),
  };
}
