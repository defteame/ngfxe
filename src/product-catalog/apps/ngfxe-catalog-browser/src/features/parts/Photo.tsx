// SPDX-License-Identifier: MPL-2.0
// A product type's lead picture.

import { type CSSProperties, memo } from "react";

import { href } from "../../model/routes.ts";
import { type Row, isProduct, nameOf } from "../../model/wire.ts";
import { PictureTile } from "../../shared/ui/PictureTile.tsx";

/** A product type's lead picture (or its model's), sized by the caller's classes or style; `lead` for a page's first. */
export const Photo = memo(function Photo({
  row,
  lead = false,
  eager = false,
  className,
  style,
}: {
  row: Row;
  lead?: boolean;
  /** Fetched at once, in a list that draws only the rows near its view. */
  eager?: boolean;
  className?: string;
  style?: CSSProperties;
}) {
  const picture = isProduct(row) ? row.picture : null;
  return (
    <PictureTile
      src={picture === null ? null : href.picture(picture.src, picture.v)}
      alt={`Nokia ${nameOf(row)}`}
      width={picture?.w ?? undefined}
      height={picture?.h ?? undefined}
      lead={lead}
      eager={eager}
      {...(className === undefined ? {} : { className })}
      {...(style === undefined ? {} : { style })}
    />
  );
});
