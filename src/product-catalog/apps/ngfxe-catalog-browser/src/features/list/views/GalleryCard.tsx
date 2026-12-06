// SPDX-License-Identifier: MPL-2.0
// A gallery's card: its picture, its words and its badge slot, the whole card one link that opens the product type in
// the side panel. While selecting, the card is a checkbox: a press or Space ticks it for the comparison.

import { type KeyboardEvent, type MouseEvent, type ReactNode, memo } from "react";

import { Checkbox } from "@ngfxe/ui-kit/components/checkbox";

import type { Details } from "../../../model/details.ts";
import type { Catalogue } from "../../../model/fields.ts";
import { membersOf, typesWords } from "../../../model/fold.ts";
import { type CellColumn, type Row, nameOf } from "../../../model/wire.ts";
import { forBrowser } from "../../../shared/lib/router.ts";
import { Link } from "../../../shared/ui/Link.tsx";
import { Photo } from "../../parts/index.ts";
import { CardBadges } from "./CardBadges.tsx";
import { CardDetails } from "./CardDetails.tsx";
import { CARD } from "./cards.ts";

export const GalleryCard = memo(function GalleryCard({
  row,
  width,
  picture,
  href,
  ticked,
  onTick,
  selecting,
  selected,
  details,
  catalogue,
  cells,
}: {
  row: Row;
  width: number;
  picture: number;
  href: string;
  /** In the comparison; null where nothing is compared. */
  ticked: boolean | null;
  onTick: (id: string) => void;
  selecting: boolean;
  selected: boolean;
  details: Details;
  catalogue: Catalogue;
  cells: ReadonlyMap<string, CellColumn>;
}): ReactNode {
  const members = membersOf(row);
  const ticking = selecting && ticked !== null;
  const named = details.fields.length === 0 ? { "aria-label": `Nokia ${nameOf(row)} (${typesWords(members)})` } : {};
  return (
    <div
      data-card={row.id}
      data-row-id={row.id}
      data-selected={selected}
      {...(ticking ? { "data-ticked": ticked } : {})}
      {...(members.length > 1 ? { "data-types": members.join(",") } : {})}
      style={{ width }}
      className={CARD}
    >
      <Link
        to={href}
        className="flex h-full flex-col outline-none"
        {...named}
        {...(ticking
          ? {
              role: "checkbox",
              "aria-checked": ticked,
              onClick: (e: MouseEvent<HTMLAnchorElement>) => {
                if (forBrowser(e)) return;
                e.preventDefault();
                onTick(row.id);
              },
              onKeyDown: (e: KeyboardEvent<HTMLAnchorElement>) => {
                if (e.key !== " ") return;
                e.preventDefault();
                onTick(row.id);
              },
            }
          : {})}
      >
        <Photo row={row} eager className="w-full shrink-0 rounded-none p-2" style={{ height: picture }} />
        <CardDetails row={row} details={details} catalogue={catalogue} cells={cells} dense={false} />
      </Link>
      <span className="pointer-events-none absolute top-2 right-2 left-10 flex justify-end empty:hidden">
        <CardBadges row={row} fields={details.fields} />
      </span>
      {ticked === true || ticking ? (
        // while selecting the card itself is the keyboard's checkbox; this box is the pointer's
        <span data-tick={row.id} className="absolute top-2 left-2 grid place-items-center rounded-sm bg-card">
          <Checkbox
            aria-label={`Compare ${row.id}`}
            checked={ticked}
            onCheckedChange={() => onTick(row.id)}
            {...(selecting ? { tabIndex: -1 } : {})}
          />
        </span>
      ) : null}
    </div>
  );
});
