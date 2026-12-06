// SPDX-License-Identifier: MPL-2.0
// The rings round the shapes the check's findings are about (`./findings.ts`).

import { CasedPath } from "./CasedPath";
import { useSession } from "./session";
import { pathData, type Drawn } from "./shapes";
import { marked, NONE } from "./findings";

/** The rings round the shapes findings are about, in the picture's pixels. */
export function FindingRings({ shapes }: { shapes: readonly Drawn[] }) {
  const findings = useSession((s) => s.checked?.result.findings ?? NONE);
  const view = useSession((s) => s.view);
  const open = useSession((s) => s.findingsOpen);
  return (
    <g aria-hidden="true" pointerEvents="none" data-finding-rings="">
      {marked(findings, view, shapes, open).map((m) => (
        <CasedPath
          key={m.n}
          d={pathData(m.shape.outline)}
          role="finding"
          width={2}
          {...(m.error ? {} : { dash: "4 3" })}
          data={{ "data-finding-ring": String(m.n) }}
        />
      ))}
    </g>
  );
}
