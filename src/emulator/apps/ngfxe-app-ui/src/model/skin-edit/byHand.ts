// SPDX-License-Identifier: MPL-2.0
// Outlines set by hand: a key or a cap the person draws, reshapes, moves or nudges in the editor — on
// the canvas, in the properties' numbers or by a mirror command — is `pinned` in the same step, so that the photo
// fitter leaves it as the person made it (`docs/formats/skin.md`, Caps: `pinned`, the format's one mark). Only keys and
// caps carry the mark. What is not the person's hand leaves it as it was: an outline selected or shown, an import, a
// copy from another view or another look (which keeps the source's), a paste. Unticking *Set by hand* in the
// properties takes the mark off, one step of its own; the next change by hand sets it again.

import { setField, viewAt, type SkinDoc, type ViewRef } from "./document";

/** Words joined as a list: `a`, `a and b`, `a, b and c`. */
export function listWords(items: readonly string[]): string {
  if (items.length <= 1) return items[0] ?? "";
  return `${items.slice(0, -1).join(", ")} and ${items[items.length - 1] ?? ""}`;
}

/** The step's document with every key and cap of the view `view` that `after` drew or changed from `before` set by
 *  hand, and the shapes newly set so, in words (`key 5`, `the cap of up and down`). A shape is matched by its place in
 *  its list while the list keeps its length, else by its name. */
export function setByHand(
  before: SkinDoc,
  after: SkinDoc,
  view: ViewRef,
): { readonly doc: SkinDoc; readonly pinned: readonly string[] } {
  const was = viewAt(before, view);
  const now = viewAt(after, view);
  if (now === undefined) return { doc: after, pinned: [] };
  let doc = after;
  const pinned: string[] = [];
  const lists = [
    { list: "keys", items: now.keys ?? [], old: was?.keys ?? [], name: (x: { key: string }) => x.key },
    {
      list: "caps",
      items: now.caps ?? [],
      old: was?.caps ?? [],
      name: (x: { keys: readonly string[] }) => x.keys.join("_"),
    },
  ] as const;
  for (const { list, items, old, name } of lists) {
    items.forEach((item, i) => {
      const n = (name as (x: unknown) => string)(item);
      const counterpart =
        old.length === items.length
          ? old[i]
          : (old as readonly unknown[]).find((x) => (name as (x: unknown) => string)(x) === n);
      const shape = (x: unknown) => {
        const o = x as { outline?: unknown; hole?: unknown };
        return JSON.stringify([o.outline, o.hole]);
      };
      const changed = counterpart === undefined || shape(counterpart) !== shape(item);
      if (!changed || (item as { pinned?: boolean }).pinned === true) return;
      doc = setField(doc, ["looks", view.look, "views", view.view, list, i, "pinned"], true);
      pinned.push(list === "keys" ? `key ${n}` : `the cap of ${n.split("_").join(" and ")}`);
    });
  }
  return { doc, pinned };
}
