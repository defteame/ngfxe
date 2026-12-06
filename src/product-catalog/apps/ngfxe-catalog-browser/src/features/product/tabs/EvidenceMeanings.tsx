// SPDX-License-Identifier: MPL-2.0
// What the evidence tags shown on a tab mean, folded under its head.

import type { ReactNode } from "react";

import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";

import { EVIDENCE_TAGS, meaningOf } from "../../../model/evidence.ts";
import { EvidenceTag } from "../../parts/index.ts";

/** The meanings of `tags` (the schema's order; a string that is no tag of the schema's last, said so). */
export function EvidenceMeanings({ tags }: { tags: ReadonlySet<string> }): ReactNode {
  const known = Object.keys(EVIDENCE_TAGS).filter((t) => tags.has(t));
  const others = [...tags].filter((t) => meaningOf(t) === null).sort();
  if (known.length + others.length === 0) return null;
  return (
    <Collapsible variant="plain" summary="Evidence tags" data-testid="evidence-tags">
      <KeyValueList className="mt-2">
        {[...known, ...others].map((tag) => (
          <KeyValue key={tag} label={<EvidenceTag evidence={tag} />}>
            {meaningOf(tag) ?? "not one of the catalog's tags"}
          </KeyValue>
        ))}
      </KeyValueList>
    </Collapsible>
  );
}
