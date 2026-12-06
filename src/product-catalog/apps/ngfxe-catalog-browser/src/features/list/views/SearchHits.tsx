// SPDX-License-Identifier: MPL-2.0
// The sentences view: the sentences that hold the query's words, each with its cell and the words marked, by phone in
// the list's order. A variant's inherited text is found once, under the type that holds it (`model/search.ts`); a
// folded model's sentences are its types' together.

import { type ReactNode, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from "@ngfxe/ui-kit/components/empty";
import { Checkbox } from "@ngfxe/ui-kit/components/checkbox";
import { CheckRow } from "@ngfxe/ui-kit/components/form-row";
import { ActionList, ActionRow, RowWords } from "@ngfxe/ui-kit/components/list";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";

import { str } from "../../../model/facts.ts";
import type { Catalogue } from "../../../model/fields.ts";
import { membersOf, typesWords } from "../../../model/fold.ts";
import { href } from "../../../model/routes.ts";
import { type Hit, PART_TITLES, SEARCH_PARTS, type SearchPart } from "../../../model/search.ts";
import { type Row, cellOf, nameOf } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import type { CompareSet } from "../../../store/prefs.ts";
import { Link } from "../../../shared/ui/Link.tsx";
import { BAND, QUIET_LINK } from "../../../shared/ui/links.ts";
import { Failed } from "../../../shared/ui/Failed.tsx";
import { Waiting } from "../../../shared/ui/Waiting.tsx";
import { EvidenceTag, Photo } from "../../parts/index.ts";

/** How many phones, and sentences a phone, are listed before a *more* button. */
const PHONES = 60;
const HITS = 6;

/** A sentence with its words marked. */
function Snippet({ hit }: { hit: Hit }) {
  const out: ReactNode[] = [];
  let at = 0;
  hit.marks.forEach(([from, to], i) => {
    if (from > at) out.push(hit.text.slice(at, from));
    out.push(
      <mark key={i} className="rounded-sm bg-selected text-foreground">
        {hit.text.slice(from, to)}
      </mark>,
    );
    at = to;
  });
  out.push(hit.text.slice(at));
  return <>{out}</>;
}

/** A cell's name as the search gives it, with the fact's number for `about.notable`. */
const cellWords = (hit: Hit) => (hit.cell === "about.notable" ? `${hit.cell}[${hit.index + 1}]` : hit.cell);

function Phone({
  row,
  hits,
  catalogue,
  compare,
  selecting,
}: {
  row: Row;
  hits: readonly Hit[];
  catalogue: Catalogue;
  compare: CompareSet | null;
  selecting: boolean;
}) {
  const [all, setAll] = useState(false);
  const shown = all ? hits : hits.slice(0, HITS);
  const gen = str(cellOf(row, "generation")) ?? "";
  const ticking = selecting && compare !== null;
  return (
    <ActionRow
      // its picture on its title's line, however many sentences it lists
      className="items-start"
      data-hits={row.id}
      data-row-id={row.id}
      {...(ticking ? { "data-ticked": compare.has(row.id) } : {})}
      lead={
        <span className="flex items-center gap-2">
          {ticking ? (
            <Checkbox
              aria-label={`Compare ${row.id}`}
              checked={compare.has(row.id)}
              onCheckedChange={() => compare.toggle(row.id)}
            />
          ) : null}
          <Link to={href.product(row.id)} tabIndex={-1} aria-hidden="true">
            <Photo row={row} className="h-row-image w-10" />
          </Link>
        </span>
      }
      info={
        <div className="flex min-w-0 flex-col gap-2">
          <RowWords
            title={
              <Link to={href.product(row.id)} className={QUIET_LINK}>
                Nokia {nameOf(row)}
              </Link>
            }
            meta={[
              typesWords(membersOf(row)),
              catalogue.get("generation")?.labels?.[gen] ?? gen,
              count(hits.length, "sentence"),
            ]}
          />
          <ol className="flex flex-col gap-1.5">
            {shown.map((hit, i) => (
              <li
                key={`${hit.id}.${hit.cell}.${hit.index}.${i}`}
                data-hit={hit.cell}
                data-of={hit.id}
                className="flex flex-wrap items-baseline gap-x-2 text-body"
              >
                <TextLink asChild className={BAND}>
                  <Link to={href.product(hit.id, "facts", `cell-${hit.cell}`)} className="shrink-0 font-mono text-note">
                    {hit.id === row.id ? "" : `${hit.id} · `}
                    {cellWords(hit)}
                  </Link>
                </TextLink>
                <span className="min-w-0 flex-1 basis-64" data-testid="snippet">
                  <Snippet hit={hit} />
                </span>
                <EvidenceTag evidence={hit.evidence} />
              </li>
            ))}
          </ol>
          {hits.length > HITS ? (
            <Button variant="ghost" size="sm" className="self-start" onClick={() => setAll((x) => !x)}>
              {all ? "Show fewer" : `${hits.length - HITS} more in this product type`}
            </Button>
          ) : null}
        </div>
      }
    />
  );
}

export function SearchHits(props: {
  /** The phones with sentences, as the list orders and folds them. */
  rows: readonly Row[];
  hitsOf: (row: Row) => readonly Hit[];
  words: readonly string[];
  parts: readonly SearchPart[];
  onParts: (parts: SearchPart[]) => void;
  /** The sentences before the list's other filters. */
  total: number;
  loading: boolean;
  error: string | null;
  onRetry: () => void;
  /** What the query's other terms wait for or failed to read, in the sentences' place; null for nothing. */
  needs: ReactNode;
  catalogue: Catalogue;
  compare: CompareSet | null;
  selecting: boolean;
}): ReactNode {
  const { rows, hitsOf, words, parts } = props;
  const [more, setMore] = useState(false);
  const shown = more ? rows : rows.slice(0, PHONES);
  const sentences = rows.reduce((n, r) => n + hitsOf(r).length, 0);
  const types = new Set(rows.flatMap((r) => hitsOf(r).map((h) => h.id))).size;
  const toggle = (p: SearchPart, on: boolean) => {
    const next = SEARCH_PARTS.filter((x) => (x === p ? on : parts.includes(x)));
    if (next.length > 0) props.onParts(next);
  };
  let body: ReactNode;
  if (props.needs !== null) body = props.needs;
  else if (words.length === 0) {
    body = (
      <Empty className="m-auto">
        <EmptyHeader>
          <EmptyTitle>Words to find in the account and the specification</EmptyTitle>
          <EmptyDescription>
            Type them in the box above: every sentence that holds them is shown with its cell and the words marked.{" "}
            <code>about~music</code> looks in the account alone, <code>spec.media~radio</code> in one cell.
          </EmptyDescription>
        </EmptyHeader>
      </Empty>
    );
  } else if (props.error !== null) {
    body = (
      <Failed error={props.error} onRetry={props.onRetry}>
        The search could not be made
      </Failed>
    );
  } else if (props.loading && rows.length === 0) body = <Waiting>Looking for the words…</Waiting>;
  else if (rows.length === 0) {
    body = (
      <Empty variant="row">
        <span>No sentence of {parts.map((p) => PART_TITLES[p]).join(", ")} holds them.</span>
        {parts.includes("facts") ? null : (
          <Button variant="outline" size="sm" onClick={() => props.onParts([...parts, "facts"])}>
            Look in the engineering cells too
          </Button>
        )}
      </Empty>
    );
  } else {
    body = (
      <>
        <ActionList lead aria-label="Sentences found">
          {shown.map((row) => (
            <Phone
              key={row.id}
              row={row}
              hits={hitsOf(row)}
              catalogue={props.catalogue}
              compare={props.compare}
              selecting={props.selecting}
            />
          ))}
        </ActionList>
        {rows.length > shown.length ? (
          <Button variant="outline" className="self-center" onClick={() => setMore(true)}>
            {count(rows.length - shown.length, "more product type", "more product types")}
          </Button>
        ) : null}
      </>
    );
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="search">
      {/* the label and the checks on one line of words, however the row wraps: a check's words stand on a field's
          lead, so the label and the count take that lead and a line of the checks' words, their smaller words on its
          baseline; the tops line up, so a tick moves nothing. Wrapped under a finger where the checks carry no lead
          (narrower than 32 rem), their lines stand a finger's pitch apart */}
      <div className="flex shrink-0 flex-wrap items-start gap-x-4 gap-y-1 px-pad py-2 hairline-b @max-lg:pointer-coarse:gap-y-[calc(var(--spacing-finger)-var(--text-body--line-height))]">
        <span className="text-body @lg:pt-(--spacing-field-lead)" data-look-in>
          <span className="text-note text-muted-foreground">Look in</span>
        </span>
        {SEARCH_PARTS.map((p) => (
          <span key={p} data-part={p}>
            <CheckRow checked={parts.includes(p)} onCheckedChange={(on) => toggle(p, on === true)}>
              {PART_TITLES[p]}
            </CheckRow>
          </span>
        ))}
        {words.length > 0 && !props.loading && props.needs === null ? (
          <span className="ml-auto text-body @lg:pt-(--spacing-field-lead)">
            <span className="text-note text-muted-foreground tabular-nums" data-testid="search-count">
              {count(sentences, "sentence")} in {count(types, "product type")}
              {props.total > sentences ? `, ${props.total} before the other filters` : ""}
            </span>
          </span>
        ) : null}
      </div>
      <div
        data-scroller="list"
        className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-contain px-pad py-4"
      >
        <div className="mx-auto flex w-full max-w-page-max flex-col gap-4">{body}</div>
      </div>
    </div>
  );
}
