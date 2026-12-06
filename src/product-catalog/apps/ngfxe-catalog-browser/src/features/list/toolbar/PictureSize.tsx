// SPDX-License-Identifier: MPL-2.0
// The pictures' size, one setting for every view that shows phones small.

import type { ReactNode } from "react";

import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";

import { THUMB_SIZES, THUMB_WORDS, type ThumbSize, readThumb } from "../../../model/thumbs.ts";

export function PictureSize({ value, onChange }: { value: ThumbSize; onChange: (size: ThumbSize) => void }): ReactNode {
  return (
    <Segmented
      size="field"
      aria-label="Picture size"
      value={value}
      onValueChange={(v) => {
        const size = readThumb(v);
        if (size !== null) onChange(size);
      }}
    >
      {THUMB_SIZES.map((size) => (
        <SegmentedItem key={size} value={size} aria-label={THUMB_WORDS[size]} data-thumb={size}>
          {size.toUpperCase()}
        </SegmentedItem>
      ))}
    </Segmented>
  );
}
