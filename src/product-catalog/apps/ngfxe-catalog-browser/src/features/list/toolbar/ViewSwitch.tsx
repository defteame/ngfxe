// SPDX-License-Identifier: MPL-2.0
// The list's view: a segment each, its words in sight.

import type { ReactNode } from "react";

import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";

import type { View } from "../../../model/list.ts";

const WORDS: Record<View, string> = { table: "Table", gallery: "Gallery", timeline: "Timeline", search: "Sentences" };

export function ViewSwitch({
  views,
  value,
  onChange,
}: {
  views: readonly View[];
  value: View;
  onChange: (view: View) => void;
}): ReactNode {
  return (
    <Segmented
      size="field"
      aria-label="View"
      value={value}
      onValueChange={(v) => {
        const next = views.find((x) => x === v);
        if (next !== undefined) onChange(next);
      }}
    >
      {views.map((v) => (
        <SegmentedItem key={v} value={v} data-view-choice={v}>
          {WORDS[v]}
        </SegmentedItem>
      ))}
    </Segmented>
  );
}
