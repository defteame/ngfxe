// SPDX-License-Identifier: MPL-2.0
// Where the focus goes once the structure has acted, so that the keys go on from the row acted on, not
// from a button gone or from the page: after a row's ⋯ menu, the row of the node the action selected (a look
// duplicated: its copy; a look moved: the look at its new place), else the row the menu was of, and a look renamed in
// place its title's field; after a dialog of the structure closes, the row of the node selected, else of the shape
// selected, else the view shown's — or the canvas where the structure is folded away; after a menu of the view part,
// its own row (`focusRow`). A row is found by its node's id
// (`data-node`, `../../model/skin-edit/structure.ts`'s `nodeId` and `shapeNodeId`).

import { nodeId, shapeNodeId } from "../../model/skin-edit/structure";
import type { Session } from "./session";
import { structureOf } from "./structureState";

/** The structure's row of the node `id`, where it is drawn. */
export function rowOf(id: string): HTMLElement | null {
  return document.querySelector<HTMLElement>(`[data-skin-structure] [role="treeitem"][data-node="${CSS.escape(id)}"]`);
}

/** The ids of the rows the focus goes to after an action, the first drawn taking it. */
function targetsOf(s: Session, own: string | null): string[] {
  const st = s.getState();
  const node = structureOf(s).getState().node;
  const [shape] = st.selection.shapes;
  return [
    ...(node === null ? [] : [nodeId(node)]),
    ...(shape === undefined ? [] : [shapeNodeId(shape)]),
    ...(own === null ? [] : [own]),
    nodeId({ kind: "view", ...st.view }),
    nodeId({ kind: "look", look: st.view.look }),
  ];
}

/** The focus on the row the action leaves to it; `own`, the row whose menu it was. A look's title
 *  edited in place keeps its field; a dialog of the structure asked takes it itself. */
export function focusAfter(s: Session, own: string | null = null): void {
  const ask = structureOf(s).getState().ask;
  if (ask !== null && ask.kind === "rename") {
    rowOf(ask.id)?.querySelector<HTMLElement>("input")?.focus();
    return;
  }
  if (ask !== null) return;
  for (const id of targetsOf(s, own)) {
    const row = rowOf(id);
    if (row !== null) {
      row.focus();
      return;
    }
  }
  document.querySelector<HTMLElement>('[data-skin-canvas] [role="application"]')?.focus();
}

/** The focus back on the row `id` a menu was of (the view part's: Escape, *Zoom to*, its eye or lock), else where
 *  the action leaves it (`focusAfter`: a dialog asked, the row gone with its outline). */
export function focusRow(s: Session, id: string): void {
  const row = structureOf(s).getState().ask === null ? rowOf(id) : null;
  if (row !== null) row.focus();
  else focusAfter(s, id);
}

/** `focusAfter` once the change has been drawn: after a key's action, whose rows are drawn again. */
export function focusAfterSoon(s: Session, own: string | null = null): void {
  setTimeout(() => {
    focusAfter(s, own);
  }, 0);
}
