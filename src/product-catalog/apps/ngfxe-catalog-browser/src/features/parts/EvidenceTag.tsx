// SPDX-License-Identifier: MPL-2.0
// An evidence string's tags, each a neutral badge in the code's face; its meaning repeats as its tooltip (the Facts
// tab lists the meanings).

import { Badge } from "@ngfxe/ui-kit/components/badge";

import { meaningOf } from "../../model/evidence.ts";

/** An evidence string: one tag or several (`[C:fw] [W]`). */
export function EvidenceTag({ evidence }: { evidence: string }) {
  return (
    <span className="inline-flex flex-wrap gap-1 align-baseline" data-evidence={evidence}>
      {evidence.split(" ").map((tag) => (
        <Badge key={tag} variant="outline" title={meaningOf(tag) ?? undefined}>
          <span className="font-mono">{tag}</span>
        </Badge>
      ))}
    </span>
  );
}
