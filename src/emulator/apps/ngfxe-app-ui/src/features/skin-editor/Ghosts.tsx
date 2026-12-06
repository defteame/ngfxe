// SPDX-License-Identifier: MPL-2.0
// Mirror mode's ghosts: each partner as a gesture leaves it, dashed teal (`./ringMarks.ts`).

import type { Ghost } from "../../model/skin-edit/tools/tool";
import { CasedPath } from "./CasedPath";
import { pathData, refId } from "./shapes";

/** Mirror mode's ghosts: each partner as the gesture leaves it, dashed teal. */
export function Ghosts({ ghosts }: { ghosts: readonly Ghost[] | null | undefined }) {
  if (ghosts === undefined || ghosts === null) return null;
  return (
    <>
      {ghosts.map((g, i) => (
        <CasedPath
          key={g.ref === undefined ? `drawing-${String(i)}` : refId(g.ref)}
          d={pathData(g.outline)}
          role="mirror"
          width={1.5}
          dash="5 3"
          data={{ "data-mirror-ghost": g.ref === undefined ? "drawing" : refId(g.ref) }}
        />
      ))}
    </>
  );
}
