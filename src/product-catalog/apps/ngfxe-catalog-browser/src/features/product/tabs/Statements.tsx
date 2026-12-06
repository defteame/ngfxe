// SPDX-License-Identifier: MPL-2.0
// A fact cell's statements: each its value (or "unknown"), its note, then its evidence tag and its source.

import type { ReactNode } from "react";

import type { Fact } from "../../../model/wire.ts";
import { EvidenceTag, RichText } from "../../parts/index.ts";

export function Statements({ statements, self }: { statements: readonly Fact[]; self: string }): ReactNode {
  return (
    <ul className="flex min-w-0 flex-col divide-y">
      {statements.map((s, i) => (
        <li key={i} className="flex min-w-0 flex-col gap-0.5 py-1.5 first:pt-0 last:pb-0">
          <span className="min-w-0 break-words">
            {s.value === null ? (
              <span className="text-muted-foreground">unknown</span>
            ) : (
              <RichText text={s.value} self={self} />
            )}
          </span>
          {s.note !== undefined ? (
            <span className="text-note text-muted-foreground">
              <RichText text={s.note} self={self} />
            </span>
          ) : null}
          <span className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5 text-note text-muted-foreground">
            <EvidenceTag evidence={s.evidence} />
            {s.source !== undefined ? (
              <span className="min-w-0 break-words">
                <RichText text={s.source} self={self} />
              </span>
            ) : null}
          </span>
        </li>
      ))}
    </ul>
  );
}
