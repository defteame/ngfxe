// SPDX-License-Identifier: MPL-2.0
// One of a model's product types on its family's page: its picture, how it relates to the model, its bands, board and
// builds, and what its own folder holds.

import type { ReactNode } from "react";

import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";

import { type Phone, firstSentence, inheritsFrom, known, picturesSameAs } from "../../model/account.ts";
import { yearOf } from "../../model/dates.ts";
import { factsOf, int, map, str, strs } from "../../model/facts.ts";
import { href } from "../../model/routes.ts";
import { type FieldValue, type ProductDetail, type ProductRow, cellOf } from "../../model/wire.ts";
import { count } from "../../model/words.ts";
import type { Resource } from "../../store/hooks.ts";
import { Failed } from "../../shared/ui/Failed.tsx";
import { Link } from "../../shared/ui/Link.tsx";
import { QUIET_LINK } from "../../shared/ui/links.ts";
import { EvidenceTag, Photo, RichText } from "../parts/index.ts";

const words = (v: FieldValue | undefined): string | null => (typeof v === "string" && v !== "" ? v : null);

/** The bands a type's Radio cell names, grouped by system: `GSM 850/900/1800/1900 · WCDMA 900/2100`. */
function bandsWords(bands: readonly string[]): string {
  const by = new Map<string, string[]>();
  for (const b of bands) {
    const [system = "", number = ""] = b.split(" ");
    by.set(system, [...(by.get(system) ?? []), number]);
  }
  return [...by].map(([system, numbers]) => `${system} ${numbers.join("/")}`).join(" · ");
}

/** A type's builds: how many, and the span of their versions and years. */
function buildsWords(r: ProductRow): string {
  const builds = int(cellOf(r, "builds")) ?? 0;
  if (builds === 0) {
    const census = words(cellOf(r, "census"));
    return census === null || census === "joined" ? "None read" : `None read (census: ${census})`;
  }
  const versions = [words(cellOf(r, "first_version")), words(cellOf(r, "last_version"))].filter((v) => v !== null);
  const years = [yearOf(words(cellOf(r, "first_build"))), yearOf(words(cellOf(r, "last_build")))].filter(
    (y) => y !== null,
  );
  const span = (xs: readonly (string | number)[]) =>
    xs.length === 0 ? null : xs[0] === xs.at(-1) ? String(xs[0]) : `${xs[0]} to ${xs.at(-1)}`;
  return [count(builds, "build"), span(versions), span(years)].filter((x) => x !== null).join(", ");
}

/** The types whose account or specification a type shows (`same_as` in `about` or `spec`), not its pictures alone. */
const sectionsFrom = (facts: ProductDetail["facts"]): string[] =>
  [str(map(facts?.about).same_as), str(map(facts?.spec).same_as)].filter((s): s is string => s !== null);

/** What a type's own folder holds, or what it overrides of its model's. A type that shows another's pictures alone
 *  (the 6500 of the 6800's builds) holds its own account and specification, and says whose pictures it shows. */
function holdsWords(detail: ProductDetail, phone: Phone | null): string {
  const facts = detail.facts;
  const pictures = phone?.pictures ?? [];
  const ownPictures = pictures.filter((p) => p.from === null).length;
  const theirs = pictures.find((p) => p.from !== null)?.from ?? null;
  if (sectionsFrom(facts).length > 0) {
    // the cells written beside `same_as`, which override the model's
    const overrides = ["about", "spec"].flatMap((section) => {
      const own = map(facts?.[section]);
      if (str(own.same_as) === null) return [];
      return Object.keys(own)
        .filter((k) => k !== "same_as" && k !== "variant")
        .map((k) => `${section}.${k}`);
    });
    return (
      (overrides.length > 0
        ? `overrides: ${overrides.join(", ")}`
        : "overrides nothing: its model's account and specification") +
      (ownPictures === 0 && pictures.length > 0 ? "; its model's pictures" : "")
    );
  }
  const own = (section: "about" | "spec") =>
    phone === null ? 0 : phone[section].cells.filter((c) => c.from === null && known(c) && c.key !== "notable").length;
  const paragraphs = own("about");
  const cells = own("spec");
  return `its own folder: ${[
    paragraphs === 0 ? "the account not written" : `${count(paragraphs, "paragraph")} of the account`,
    cells === 0 ? "the specification not written" : `${count(cells, "cell")} of the specification`,
    ownPictures > 0 ? count(ownPictures, "picture") : theirs !== null ? `the pictures of ${theirs}` : "no pictures",
  ].join(", ")}`;
}

export function TypeCard({
  row,
  detail,
  read,
  phone,
  lead,
  current,
}: {
  row: ProductRow;
  detail: ProductDetail | undefined;
  /** The type's own read, for its failure. */
  read: Resource<ProductDetail> | undefined;
  phone: Phone | null;
  /** The model's lead type. */
  lead: string;
  /** The type the page was opened from. */
  current: boolean;
}): ReactNode {
  const facts = detail?.facts ?? null;
  const from = inheritsFrom(facts);
  const line = phone?.about.cells
    .find((c) => c.key === "variant" && c.from === null)
    ?.statements.find((s) => s.value !== null)?.value;
  const board = factsOf(map(facts?.boards).engine)[0];
  const bands = bandsWords(strs(cellOf(row, "bands")));
  const names = strs(cellOf(row, "names")).filter((n) => n !== row.model);
  return (
    <li
      data-type={row.id}
      data-current={current}
      aria-current={current ? "page" : undefined}
      className="flex min-w-0 gap-3 rounded-lg border bg-card p-3 data-[current=true]:border-selected-border data-[current=true]:bg-selected-card"
    >
      <Photo row={row} className="h-row-page w-14 shrink-0" />
      <div className="flex min-w-0 flex-1 flex-col gap-1.5 text-body">
        <div className="flex min-w-0 flex-col gap-0.5">
          <Link to={href.product(row.id)} className={QUIET_LINK}>
            <span className="font-mono font-strong">{row.id}</span>
          </Link>
          <span className="text-note text-muted-foreground" data-testid="role">
            {sectionsFrom(facts).length > 0
              ? `inherits ${from.join(", ")}`
              : from.length > 0
                ? `shows the pictures of ${picturesSameAs(facts) ?? from.join(", ")}`
                : row.id === lead
                  ? "the model's own folder"
                  : "a type of its own, sold under the model's name"}
          </span>
        </div>
        {line !== undefined && line !== null ? (
          <p className="text-pretty">
            <RichText text={firstSentence(line)} self={row.id} />
          </p>
        ) : null}
        <KeyValueList>
          {names.length > 0 ? <KeyValue label="Sold as">{names.join(", ")}</KeyValue> : null}
          {bands !== "" ? <KeyValue label="Bands">{bands}</KeyValue> : null}
          <KeyValue label="Board">
            {board?.value ?? (
              <>
                <span className="text-muted-foreground">unknown</span> <EvidenceTag evidence="[U]" />
              </>
            )}
          </KeyValue>
          <KeyValue label="Builds">{buildsWords(row)}</KeyValue>
        </KeyValueList>
        <span className="text-note text-muted-foreground" data-testid="holds">
          {detail === undefined ? (read?.status === "error" ? "" : "reading…") : holdsWords(detail, phone)}
        </span>
        {read?.status === "error" ? (
          <Failed error={read.error} onRetry={read.retry}>
            {row.id} could not be read
          </Failed>
        ) : null}
      </div>
    </li>
  );
}
