// SPDX-License-Identifier: MPL-2.0
// A product type's head: its pictures beside its readings in short (generation, family, UI), the comparison and the
// family, the one-line description, the dates and the specification; or, where the account and the specification are
// not written, what the page shows instead.

import { ScaleIcon, UsersIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Button, buttonVariants } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Skeleton } from "@ngfxe/ui-kit/components/form";

import { type Phone, type Picture, firstSentence, known } from "../../model/account.ts";
import { formatPartialDate } from "../../model/dates.ts";
import { int, str } from "../../model/facts.ts";
import { UNKNOWN_FAMILY } from "../../model/generated/schema.ts";
import { valueText } from "../../model/list.ts";
import { href } from "../../model/routes.ts";
import { type ProductRow, cellOf } from "../../model/wire.ts";
import { count } from "../../model/words.ts";
import { useLookups } from "../../store/hooks.ts";
import { useCompare } from "../../store/prefs.ts";
import { Link } from "../../shared/ui/Link.tsx";
import { EvidenceTag, RichText } from "../parts/index.ts";
import { type Cite, Markers } from "./Markers.tsx";
import { SpecCard } from "./SpecCard.tsx";
import { PhotoGallery } from "./photos/PhotoGallery.tsx";

/** The dates as words: announced and released at their precision, then the builds read. */
function datesOf(row: ProductRow): ReactNode[] {
  const announced = str(cellOf(row, "announced"));
  const released = str(cellOf(row, "released"));
  const builds = int(cellOf(row, "builds")) ?? 0;
  const out: ReactNode[] = [];
  if (announced !== null)
    out.push(
      <>
        Announced <time dateTime={announced}>{formatPartialDate(announced)}</time>
      </>,
    );
  if (released !== null)
    out.push(
      <>
        {out.length === 0 ? "Released" : "released"} <time dateTime={released}>{formatPartialDate(released)}</time>
      </>,
    );
  out.push(builds === 0 ? "no build read" : `${count(builds, "build")} read`);
  return out;
}

export function ProductHead({
  row,
  phone,
  failed,
  written,
  cite,
  onOpen,
  onAll,
}: {
  row: ProductRow;
  /** Null while its files are read. */
  phone: Phone | null;
  /** Its files could not be read: the tabs say why. */
  failed: boolean;
  /** Its account or specification holds a known statement. */
  written: boolean;
  cite: Cite;
  onOpen: (picture: Picture) => void;
  /** Opens the Photos tab. */
  onAll: () => void;
}): ReactNode {
  const lookups = useLookups();
  const compare = useCompare();
  const { id } = row;
  const generationDef = lookups.productCatalogue.get("generation");
  const category = str(cellOf(row, "category"));
  const engineering = [
    row.generation === null || generationDef === undefined ? row.generation : valueText(generationDef, row.generation),
    row.family !== null && row.family !== UNKNOWN_FAMILY ? row.family.toUpperCase() : null,
    str(cellOf(row, "ui")),
    category !== null && category !== "phone" ? category : null,
  ].filter((x): x is string => x !== null);
  const lineCell = [
    phone?.about.cells.find((c) => c.key === "variant"),
    phone?.about.cells.find((c) => c.key === "overview"),
  ].find((c) => known(c));
  const line = lineCell?.statements.find((s) => s.value !== null);
  const inComparison = compare.has(id);
  return (
    <div
      className="grid grid-cols-1 gap-x-8 gap-y-6 @3xl:grid-cols-[18rem_minmax(0,1fr)] @6xl:grid-cols-[20rem_minmax(0,1fr)]"
      data-testid="phone-head"
    >
      {/* no pictures to show when the type could not be read: its tabs say why */}
      {failed ? null : phone === null ? (
        <Skeleton corner="card" className="aspect-4/5 w-full" />
      ) : (
        <PhotoGallery key={id} phone={phone} row={row} onOpen={onOpen} onAll={onAll} />
      )}
      <div className="flex min-w-0 flex-col gap-4">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <p className="min-w-0 text-body text-muted-foreground" data-testid="engineering">
            <span className="font-mono text-foreground">{id}</span>
            {engineering.map((e) => ` · ${e}`).join("")}
          </p>
          <div className="ml-auto flex flex-wrap items-center gap-2">
            <Button variant="outline" size="sm" aria-pressed={inComparison} onClick={() => compare.toggle(id)}>
              <ScaleIcon aria-hidden="true" /> {inComparison ? "In the comparison" : "Add to comparison"}
            </Button>
            <Link
              to={href.family(id)}
              page
              className={buttonVariants({ variant: "outline", size: "sm" })}
              data-testid="family-link"
            >
              <UsersIcon aria-hidden="true" /> Family
            </Link>
          </div>
        </div>
        {line !== undefined && phone !== null ? (
          <p className="text-title text-pretty" data-testid="summary-line">
            <RichText text={firstSentence(line.value ?? "")} self={id} />
            <Markers source={line.source} phone={phone} cite={cite} from={lineCell?.from ?? null} />
          </p>
        ) : null}
        <p className="flex flex-wrap gap-x-1.5 text-note text-muted-foreground" data-testid="dates">
          {/* each date with the dot after it, so a dot ends a line and never starts one */}
          {datesOf(row).map((d, i, all) => (
            <span key={i} className="whitespace-nowrap">
              {d}
              {i < all.length - 1 ? <span aria-hidden="true"> ·</span> : null}
            </span>
          ))}
        </p>
        {phone === null ? null : written ? (
          <SpecCard phone={phone} cite={cite} />
        ) : (
          <Empty variant="row" data-testid="unwritten">
            <p className="flex flex-col gap-1">
              <span className="font-strong text-foreground">The account and the specification are not written yet</span>
              <span>
                Every cell of the account and the specification is unknown <EvidenceTag evidence="[U]" /> until they are
                written from public sources, Nokia&rsquo;s own first. Below are the catalog&rsquo;s engineering record:{" "}
                {phone.pictures.length > 0 ? "the pictures, " : ""}the facts read in Nokia&rsquo;s documents and the
                firmware, the hardware it carries and the builds.
                {phone.missing.length > 0 ? ` Reading ${phone.missing.join(", ")}…` : ""}
              </span>
            </p>
          </Empty>
        )}
      </div>
    </div>
  );
}
