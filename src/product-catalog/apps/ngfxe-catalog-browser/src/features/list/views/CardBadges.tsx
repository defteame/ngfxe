// SPDX-License-Identifier: MPL-2.0
// A card's badges, as the toolbar's Details choose them, in its one badge slot over the card's picture: on a floating
// ground of their own (the kit's `FLOATING`), so their words keep their contrast over any picture, light or dark.

import { ImageOffIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { cn } from "@ngfxe/ui-kit/utils";

import { type Row, cellOf } from "../../../model/wire.ts";
import { int, str } from "../../../model/facts.ts";
import { count } from "../../../model/words.ts";

/** The badges a card shows: those ticked in its details. */
export function CardBadges({ row, fields }: { row: Row; fields: readonly string[] }): ReactNode {
  const out: ReactNode[] = [];
  const photo = cellOf(row, "photo");
  if (fields.includes("badge.photo") && photo !== "own") {
    const of = str(cellOf(row, "photo_of"));
    out.push(
      <Badge
        key="photo"
        variant="outline"
        title={of !== null && photo === "shared" ? `No photo of its own: shows the ${of}'s` : "No photo"}
        data-badge="photo"
      >
        <ImageOffIcon aria-hidden="true" />
        {of !== null && photo === "shared" ? `The ${of}'s` : "No photo"}
      </Badge>,
    );
  }
  const category = str(cellOf(row, "category"));
  if (fields.includes("badge.category") && category !== null && category !== "phone") {
    out.push(
      <Badge key="category" variant="outline" data-badge="category">
        {category}
      </Badge>,
    );
  }
  const pictures = int(cellOf(row, "photos")) ?? 0;
  if (fields.includes("badge.pictures") && pictures > 0) {
    out.push(
      <Badge key="pictures" variant="outline" data-badge="pictures">
        {count(pictures, "picture")}
      </Badge>,
    );
  }
  return out.length === 0 ? null : (
    <span data-badges="" className={cn(FLOATING, "flex flex-wrap justify-end gap-1 p-0.5")}>
      {out}
    </span>
  );
}
