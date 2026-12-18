// SPDX-License-Identifier: MPL-2.0
// The core's check on the canvas: the findings' drawer over the canvas's right edge (shown and hidden by the top row's
// count, numbered findings in the core's words, each showing its view and shape), the rings and numbered badges on the
// shapes findings point at (solid for errors, hollow for notes while the drawer is open), and stepping with F8 or the
// quote key (Shift: back). Drawn by `./FindingsDrawer.tsx`, `./FindingRings.tsx` and `./FindingBadges.tsx`. A note of
// the fit is said in the app's own words (`findingWords`): the look by its title, the keys, lights and displays by their
// names for people.

import { createStore, type StoreApi } from "zustand/vanilla";
import type { SkinFinding } from "@ngfxe/core";
import { displayWords, lightWords } from "../../model/skin/faceWords";
import { keyWords } from "../../model/skin/keys";
import type { Session } from "./session";
import type { Drawn } from "./shapes";

/** The id of the findings' list (the top row's count shows and folds it). */
export const FINDINGS_LIST = "ngfxe-skin-findings";

/** The drawer's width, CSS pixels (a finding shown is brought into view in the part of the canvas it leaves). */
export const DRAWER_PX = 288;

/** The finding shown last (by its place in the check's list), a session's. */
export interface Shown {
  readonly at: number | null;
}

const shownOf = new WeakMap<Session, StoreApi<Shown>>();

/** The session `s`'s finding shown (made the first time it is asked for). */
export function findingShown(s: Session): StoreApi<Shown> {
  let v = shownOf.get(s);
  if (v === undefined) {
    v = createStore<Shown>(() => ({ at: null }));
    shownOf.set(s, v);
  }
  return v;
}

/** The finding after `at` (or before it, `dir` -1), round at the list's ends; the first (or the last) where none is
 *  shown. */
export function stepOf(at: number | null, n: number, dir: 1 | -1): number | null {
  if (n === 0) return null;
  if (at === null || at >= n) return dir === 1 ? 0 : n - 1;
  return (at + dir + n) % n;
}

/** The findings of the view shown that are about a shape it draws: each its number (its place in the list, from 1),
 *  whether it is an error, and the shape as drawn. */
export function findingsOn(
  findings: readonly SkinFinding[],
  view: { look: number; view: number },
  shapes: readonly Drawn[],
): { n: number; error: boolean; shape: Drawn }[] {
  return findings.flatMap((f, i) => {
    // the core names a look by its index in the package (`skin`, as its findings have it)
    if (f.skin !== view.look || f.view !== view.view || f.shape == null) return [];
    const at = f.shape;
    const shape = shapes.find((s) => s.ref.kind === at.kind && s.ref.index === at.index);
    return shape === undefined ? [] : [{ n: i + 1, error: f.error, shape }];
  });
}

/** The marks of what is shown: errors always, notes while the drawer is open. */
export function marked(
  findings: readonly SkinFinding[],
  view: { look: number; view: number },
  shapes: readonly Drawn[],
  open: boolean,
): { n: number; error: boolean; shape: Drawn }[] {
  return findingsOn(findings, view, shapes).filter((m) => m.error || open);
}

export const NONE: readonly SkinFinding[] = [];

/** Names in a sentence: `a, b or c`. */
function either(names: readonly string[]): string {
  const last = names.at(-1) ?? "";
  return names.length < 2 ? last : `${names.slice(0, -1).join(", ")} or ${last}`;
}

/** Words as a screen reader says them: the core's code marks (backticks) dropped, the words they mark kept. */
export function spokenWords(words: string): string {
  return words.replaceAll("`", "");
}

/**
 * A finding in words for people: a note of the fit (its `about`) said with the app's own names, its look by its title
 * in `looks` (the package's) and the phone's keys, lights and displays by theirs in a sentence (`keyWords`,
 * `lightWords`, `displayWords`); any other line, or a note whose look is not there, in the core's words.
 */
export function findingWords(f: SkinFinding, looks: readonly { id: string; title: string }[]): string {
  const about = f.about;
  const look = f.skin == null ? undefined : looks[f.skin];
  if (about === undefined || look === undefined) return f.words;
  const name = look.title.trim() === "" ? look.id : look.title;
  const first = about.names[0] ?? "";
  switch (about.kind) {
    case "keys":
      return `${name} has no place for the ${either(about.names.map((n) => keyWords(n)))}. The phone's menu still offers ${
        about.names.length === 1 ? "it" : "them"
      }.`;
    case "display":
      return `No view of ${name} shows the ${displayWords(first)}.`;
    case "light":
      return `No view of ${name} shows the ${lightWords(first)}.`;
    case "pose":
      // a pose's id is its words (`closed`, `open`)
      return `${name} has no front view with the phone ${first.replaceAll(/[.-]/g, " ")}, so it is not offered then.`;
    case "model":
      return `${name} is a 3D model. This app does not draw 3D models, so it is left out.`;
  }
}
