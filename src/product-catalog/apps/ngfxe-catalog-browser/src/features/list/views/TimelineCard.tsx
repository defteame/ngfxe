// SPDX-License-Identifier: MPL-2.0
// A timeline's card at its date: its picture with its words beside it, one link that opens the product type in the
// side panel, and under it a bar as long as its date's precision. While selecting, the card is a checkbox.

import { type KeyboardEvent, type MouseEvent, type ReactNode, memo } from "react";

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Checkbox } from "@ngfxe/ui-kit/components/checkbox";
import { cn } from "@ngfxe/ui-kit/utils";

import { formatPartialDate } from "../../../model/dates.ts";
import type { Details } from "../../../model/details.ts";
import type { Catalogue } from "../../../model/fields.ts";
import { membersOf, typesWords } from "../../../model/fold.ts";
import { thumbWidth } from "../../../model/thumbs.ts";
import type { Placed } from "../../../model/timeline.ts";
import { type CellColumn, nameOf } from "../../../model/wire.ts";
import { forBrowser } from "../../../shared/lib/router.ts";
import { Link } from "../../../shared/ui/Link.tsx";
import { Photo } from "../../parts/index.ts";
import { CardBadges } from "./CardBadges.tsx";
import { CardDetails } from "./CardDetails.tsx";
import { CARD } from "./cards.ts";

export const TimelineCard = memo(function TimelineCard({
  placed,
  left,
  top,
  width,
  height,
  thumb,
  axisTitle,
  href,
  selected,
  ticking,
  ticked,
  onTick,
  details,
  catalogue,
  cells,
}: {
  placed: Placed;
  left: number;
  top: number;
  width: number;
  height: number;
  /** The picture's height. */
  thumb: number;
  axisTitle: string;
  href: string;
  selected: boolean;
  ticking: boolean;
  ticked: boolean;
  onTick: (id: string) => void;
  details: Details;
  catalogue: Catalogue;
  cells: ReadonlyMap<string, CellColumn>;
}): ReactNode {
  const { row } = placed;
  const members = membersOf(row);
  const worded = details.fields.some((f) => !f.startsWith("badge."));
  return (
    <Link
      to={href}
      data-card={row.id}
      data-row-id={row.id}
      data-selected={selected}
      {...(members.length > 1 ? { "data-types": members.join(",") } : {})}
      {...(ticking
        ? {
            "data-ticked": ticked,
            role: "checkbox",
            "aria-checked": ticked,
            // a press or Space ticks it; Ctrl or Cmd with a press still opens its page in a new tab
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
      // a card with words is named by them, its place on the axis said beside them; a picture alone by this label
      {...(worded
        ? {}
        : {
            "aria-label": `Nokia ${nameOf(row)} (${typesWords(members)}), ${axisTitle.toLowerCase()} ${formatPartialDate(placed.text)}`,
          })}
      style={{ left, top, width, height }}
      className={cn(
        CARD,
        interactive({ focus: "outside", icon: "none", dim: false }),
        "absolute z-(--z-raised) flex items-stretch gap-2 overflow-visible",
        worded && "pr-2",
      )}
    >
      <span style={{ width: thumbWidth(thumb) }} className="relative flex shrink-0 items-center">
        <Photo
          row={row}
          eager
          className={cn("size-full p-0.5", worded ? "rounded-l-lg rounded-r-none" : "rounded-lg")}
        />
        {worded ? null : (
          <span className="absolute top-1 right-1 empty:hidden">
            <CardBadges row={row} fields={details.fields} />
          </span>
        )}
        {ticking ? (
          // the card itself is the checkbox (the keyboard's and the pointer's): this one only shows its state, on the
          // card's ground over the picture, as the gallery's does
          <span
            aria-hidden="true"
            data-tick={row.id}
            className="pointer-events-none absolute top-1 left-1 grid place-items-center rounded-sm bg-card"
          >
            <Checkbox checked={ticked} tabIndex={-1} />
          </span>
        ) : null}
      </span>
      <CardDetails row={row} details={details} catalogue={catalogue} cells={cells} dense />
      {worded ? (
        <span className="sr-only" data-axis-date="">
          , {axisTitle.toLowerCase()} {formatPartialDate(placed.text)}
        </span>
      ) : null}
      {/* the date's span, its precision */}
      <span
        aria-hidden="true"
        style={{ width: placed.span }}
        className="absolute -bottom-1.5 left-0 h-0.5 rounded-full bg-muted-foreground"
      />
    </Link>
  );
});
