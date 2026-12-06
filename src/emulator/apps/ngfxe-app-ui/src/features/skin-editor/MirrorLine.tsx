// SPDX-License-Identifier: MPL-2.0
// The mirror's line at the editor's foot while mirror mode is on: what mirrors each selected shape ("4 and 6 mirror
// each other", "5 is symmetric"), else how many pairs and symmetric shapes the view has, as the canvas's marks and the
// mirror panel decide it (`./MirrorMarks.tsx`, `./MirrorPanel.tsx`), once a gesture ends. The first selected shape's
// link is readable on it whether the panel is open or not (`data-mirror-link`: `answers`, `not` or `none`;
// `data-mirror-off`: the largest gap in the frame, picture pixels).

import { useMemo } from "react";

import { sameShape } from "../../model/skin-edit/document";
import { linkOf, linksOf, partnerOf, shortName } from "../../model/skin-edit/partners";
import { axisOfSession, docNow, shownView, useSession } from "./session";

/** How many pairs and shapes their own mirror link on a view, in words ("Mirror: 9 pairs and 1 shape its own
 *  mirror"); null where none does. */
export function countWords(pairs: number, selves: number): string | null {
  const p = pairs === 0 ? null : `${String(pairs)} pair${pairs === 1 ? "" : "s"}`;
  const s = selves === 0 ? null : selves === 1 ? "1 symmetric shape" : `${String(selves)} symmetric shapes`;
  return p === null && s === null ? null : `Mirror: ${[p, s].filter((w) => w !== null).join(" and ")}`;
}

/** The mirror's line at the editor's foot while it is on: what mirrors the selection ("4 and 6 mirror each other"),
 *  else how many pairs and shapes their own mirror link on the view. */
export function MirrorLine() {
  const on = useSession((s) => s.mirror);
  const doc = useSession(docNow);
  const view = useSession((s) => s.view);
  const held = useSession(axisOfSession);
  const gesture = useSession((s) => s.gesture);
  const drawn = useSession((s) => shownView(s) !== null);
  const shapes = useSession((s) => s.selection.shapes);
  const links = useMemo(
    () => (on && !gesture ? linksOf(doc, view, held.axis) : null),
    [on, gesture, doc, view, held.axis],
  );
  // nothing drawn (a generic look, a model's): no mirror to speak of
  if (!on || links === null || !drawn) return null;
  const parts = shapes.flatMap((r, i) => {
    const a = shortName(doc, r);
    const l = linkOf(links, r);
    if (l === undefined) return [`${a} has no mirror`];
    if (l.kind === "self") return [l.why === null ? `${a} is symmetric` : `${a} is not symmetric`];
    const o = partnerOf(l, r);
    // a pair both of whose shapes are selected said once
    if (shapes.slice(0, i).some((x) => sameShape(x, o))) return [];
    const b = shortName(doc, o);
    return [l.why === null ? `${a} and ${b} mirror each other` : `${a} and ${b} do not mirror each other`];
  });
  const counted = countWords(
    links.pairs.filter((p) => p.why === null).length,
    links.selves.filter((x) => x.why === null).length,
  );
  // nothing selected and nothing that mirrors: nothing to say
  const words = parts.length > 0 ? parts.join(" · ") : counted;
  if (words === null) return null;
  const [first] = shapes;
  const link = first === undefined ? undefined : linkOf(links, first);
  return (
    <span
      data-mirror-line=""
      data-mirror-link={
        first === undefined ? undefined : link === undefined ? "none" : link.why === null ? "answers" : "not"
      }
      data-mirror-off={link?.why === null && link.own !== null ? link.own.off.toFixed(3) : undefined}
    >
      {words}
    </span>
  );
}
