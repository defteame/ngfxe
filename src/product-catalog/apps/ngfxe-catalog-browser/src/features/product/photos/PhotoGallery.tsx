// SPDX-License-Identifier: MPL-2.0
// A product type's pictures at the head of its page: the chosen one large (a press opens the viewer), a strip of those
// the filters keep, a quiet tile for each side not found, and the view and colour filters. A variant shows its
// model's pictures.

import { type ReactNode, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { cn } from "@ngfxe/ui-kit/utils";

import {
  type Phone,
  type Picture,
  filterPictures,
  missingSides,
  pictureFacets,
  pictureWords,
} from "../../../model/account.ts";
import { str } from "../../../model/facts.ts";
import { href } from "../../../model/routes.ts";
import type { ProductRow } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import { useLookups } from "../../../store/hooks.ts";
import { Link } from "../../../shared/ui/Link.tsx";
import { LINK } from "../../../shared/ui/links.ts";
import { Photo } from "../../parts/index.ts";
import { PictureImage, pictureKey } from "./PictureImage.tsx";

/** The most tiles the strip shows; with more pictures, the last tile leads to the Photos tab. */
const STRIP = 8;

/** How many pictures, how many colours, which kinds. */
function countWords(pictures: readonly Picture[]): string {
  const colours = pictureFacets(pictures).colours.length;
  const kinds = [...new Set(pictures.map((p) => str(p.record.kind)).filter((k): k is string => k !== null))];
  return [
    count(pictures.length, "picture"),
    colours > 0 ? count(colours, "colour") : null,
    kinds.length > 0 ? kinds.map((k) => (k.endsWith("photo") ? `${k}s` : k)).join(", ") : null,
  ]
    .filter((x) => x !== null)
    .join(" · ");
}

/** A strip tile's frame: its edge on hover, the selection's on the one shown large. */
const TILE = cn(
  interactive({ focus: "outside", icon: "none" }),
  "flex min-h-row-image w-full flex-col items-center gap-1 rounded-md border bg-card p-1 transition-colors duration-(--dur-fast) hover:border-edge-hover aria-pressed:border-selected-border aria-pressed:hover:border-selected-border",
);

export function PhotoGallery({
  phone,
  row,
  onOpen,
  onAll,
}: {
  phone: Phone;
  row: ProductRow;
  onOpen: (picture: Picture) => void;
  /** Opens the Photos tab. */
  onAll: () => void;
}): ReactNode {
  const lookups = useLookups();
  const [view, setView] = useState<string | null>(null);
  const [colour, setColour] = useState<string | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const all = phone.pictures;
  const shown = filterPictures(all, view, colour);
  const current = shown.find((p) => pictureKey(p) === chosen) ?? shown[0];
  const facets = pictureFacets(all);
  const from = all[0]?.from ?? null;
  // the model of the type whose pictures these are, where they are another's
  const fromModel = from === null ? null : (lookups.productById.get(from)?.model ?? null);
  const visible = shown.length > STRIP ? shown.slice(0, STRIP - 1) : shown;
  const more = shown.length - visible.length;
  const missing = view === null && colour === null && more === 0 ? missingSides(all) : [];

  if (all.length === 0) {
    return (
      <div className="flex w-full flex-col items-center gap-2" data-testid="gallery">
        <Photo row={row} lead className="aspect-4/5 w-full" />
        <span className="text-center text-note text-muted-foreground">
          {phone.missing.length > 0 ? `Reading the pictures of ${phone.missing.join(", ")}…` : "No pictures yet"}
        </span>
      </div>
    );
  }
  const filter = (pressed: boolean, label: string, key: string, onClick: () => void) => (
    <Button
      key={key}
      variant="outline"
      size="xs"
      data-filter={key}
      aria-pressed={pressed}
      onClick={onClick}
      className="min-w-target"
    >
      {label}
    </Button>
  );
  return (
    <div className="flex w-full min-w-0 flex-col gap-2" data-testid="gallery">
      {current !== undefined ? (
        <button
          type="button"
          data-testid="gallery-lead"
          data-picture={current.file}
          aria-label={`See it larger: ${pictureWords(current)}`}
          onClick={() => onOpen(current)}
          className={cn(
            interactive({ focus: "apart", icon: "none" }),
            "flex w-full cursor-zoom-in flex-col gap-1 rounded-lg",
          )}
        >
          <span className="block aspect-4/5 max-h-80 w-full overflow-hidden rounded-lg bg-catalog-picture p-3">
            <PictureImage picture={current} alt={`Nokia ${fromModel ?? row.model}, ${pictureWords(current)}`} lead />
          </span>
          <span className="text-center text-note text-muted-foreground">{pictureWords(current)}</span>
        </button>
      ) : (
        <div className="grid aspect-4/5 max-h-80 w-full place-items-center rounded-lg border bg-tint p-4 text-center text-body text-muted-foreground">
          No picture holds both: {[view, colour].filter((x) => x !== null).join(" and ")}
        </div>
      )}
      <ul className="grid grid-cols-4 gap-1.5" aria-label="The pictures" data-testid="strip">
        {visible.map((p) => (
          <li key={pictureKey(p)}>
            <button
              type="button"
              data-picture={p.file}
              aria-pressed={p === current}
              aria-label={`${pictureWords(p)}${p === all[0] ? ", the lead" : ""}`}
              onClick={() => (p === current ? onOpen(p) : setChosen(pictureKey(p)))}
              className={cn(TILE, "h-full")}
            >
              <span className="block h-picture-row w-full overflow-hidden rounded-sm bg-catalog-picture">
                <PictureImage picture={p} alt="" />
              </span>
              <span
                className="line-clamp-2 w-full text-center text-micro break-words text-muted-foreground"
                title={[p.view, p.colour].filter((x) => x !== null).join(" · ")}
              >
                {[p.view, p.colour].filter((x) => x !== null).join(" · ")}
              </span>
            </button>
          </li>
        ))}
        {more > 0 ? (
          <li>
            <button
              type="button"
              data-testid="strip-more"
              onClick={onAll}
              className={cn(TILE, "h-full justify-center")}
            >
              <span className="text-body font-strong">+{more}</span>
              <span className="text-micro text-muted-foreground">in Photos</span>
            </button>
          </li>
        ) : null}
        {missing.map((side) => (
          <li
            key={side}
            className="flex min-h-row-image items-end justify-center rounded-md border bg-tint p-1 text-micro text-muted-foreground"
          >
            No {side}
          </li>
        ))}
      </ul>
      <p className="text-note text-muted-foreground" data-testid="gallery-count">
        {countWords(all)}
        {shown.length !== all.length ? ` · ${shown.length} shown` : ""}
        {from !== null ? (
          <>
            {" "}
            · the pictures of{" "}
            <Link to={href.product(from)} className={LINK}>
              {fromModel ?? from} {from}
            </Link>
          </>
        ) : null}
      </p>
      {facets.views.length + facets.colours.length > 1 ? (
        <div className="flex flex-wrap gap-1" role="group" aria-label="Show the pictures of a view or a colour">
          {filter(view === null && colour === null, "all", "all", () => {
            setView(null);
            setColour(null);
          })}
          {facets.views.map((v) => filter(view === v, v, `view:${v}`, () => setView(view === v ? null : v)))}
          {facets.colours.map((c) => filter(colour === c, c, `colour:${c}`, () => setColour(colour === c ? null : c)))}
        </div>
      ) : null}
    </div>
  );
}
