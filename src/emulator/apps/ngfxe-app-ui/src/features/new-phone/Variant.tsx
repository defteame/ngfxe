// SPDX-License-Identifier: MPL-2.0
// The build card's variant: once the card has its files, the variant it builds in one line (*Variant: Euro G — English,
// French, German, Spanish, Arabic · tested*) and Change…, which opens the variants as one list in three groups
// (Standard, Country editions, Operator editions; the reference variant first and marked), each entry's languages
// spelled out, with a search by language, country, operator or product code (`../../model/library/variants.ts`). The
// reference variant is the default, so nobody has to choose. Another variant reads *untested variant*; every variant of
// a version no build registers reads *untested version* (the card says why above).

import { useEffect, useMemo, useState } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { RadioCard, RadioCards } from "@ngfxe/ui-kit/components/radio-card";
import { SearchField } from "@ngfxe/ui-kit/components/search-field";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import type { BuildSupport, Trial, VariantOffer } from "../../core/types";
import { cn } from "@ngfxe/ui-kit/utils";
import { useApp, useAppStore } from "../../store/context";
import {
  buildMark,
  chosenEntry,
  entryMark,
  grouped,
  languagesOf,
  NOT_TRIALLED,
  OPERATOR_WORDS,
  search,
  TRIALLED,
  variantName,
} from "../../model/library/variants";

/** One entry of the list: a radio card of its group, its name and mark the title, its languages and codes the note.
 *  A click chooses it and closes the list; a key that moves the choice (an arrow, Space) chooses it and leaves the list
 *  open, so the keys can walk on. */
function Entry({ e, choose, trial }: { e: VariantOffer; choose: (close: boolean) => void; trial: Trial | undefined }) {
  const langs = languagesOf(e).join(", ");
  const mark = entryMark(e, trial);
  const codes = e.codes.length;
  return (
    <RadioCard
      value={e.die}
      disabled={!e.complete}
      data-variant-entry={e.slug ?? ""}
      onClick={(ev) => {
        choose(ev.detail !== 0);
      }}
      title={
        <span className="flex flex-wrap items-center gap-2">
          {variantName(e)}
          <Badge variant={mark === TRIALLED ? "outline" : "warning"} size="note">
            {mark}
          </Badge>
        </span>
      }
      note={
        <>
          {langs !== "" && langs !== variantName(e) ? <span className="block">{langs}</span> : null}
          <span className="block">
            {codes > 0
              ? `${codes === 1 ? "product code" : `${codes} product codes`} ${e.codes.slice(0, 3).join(", ")}${
                  codes > 3 ? ", …" : ""
                }`
              : `pack ${e.letter ?? "?"}`}
            {e.kind === "operator" ? ` · ${OPERATOR_WORDS}` : ""}
            {!e.complete ? (e.lacks !== undefined ? ` · needs ${e.lacks}` : " · incomplete") : ""}
          </span>
        </>
      }
    />
  );
}

/** The list: searched, in its groups. */
function List({
  entries,
  current,
  choose,
  trial,
}: {
  entries: readonly VariantOffer[];
  current: VariantOffer | undefined;
  choose: (e: VariantOffer, close: boolean) => void;
  trial: Trial | undefined;
}) {
  const [q, setQ] = useState("");
  const found = useMemo(() => search(entries, q), [entries, q]);
  const groups = useMemo(() => grouped(found), [found]);
  return (
    <div className="flex flex-col gap-3 rounded-lg border bg-card p-3" data-variant-list="">
      <SearchField
        placeholder="Search variants"
        aria-label="Search the variants"
        clearLabel="Clear the search"
        value={q}
        onValueChange={setQ}
      />
      {groups.length === 0 ? (
        <p className="text-body text-muted-foreground" role="status">
          No matches.
        </p>
      ) : (
        groups.map((g) => (
          <section key={g.kind} aria-label={g.title} data-variant-group={g.kind} className="flex flex-col gap-1">
            <SectionLabel asChild>
              <h4>
                {g.title} ({g.entries.length})
              </h4>
            </SectionLabel>
            <RadioCards aria-label={g.title} value={current?.die ?? ""}>
              {g.entries.map((e) => (
                <Entry
                  key={e.die}
                  e={e}
                  choose={(close) => {
                    choose(e, close);
                  }}
                  trial={trial}
                />
              ))}
            </RadioCards>
          </section>
        ))
      )}
    </div>
  );
}

/** The card's variant; nothing until the card has its files, nor for a package that lists none. `needs`: the files it
 *  still needs that no row of the card names. */
export function VariantChoice({
  b,
  ready,
  can,
  needs,
}: {
  b: BuildSupport;
  ready: boolean;
  can: boolean;
  needs: string | null;
}) {
  const store = useAppStore();
  const listed = useApp((s) => s.variants[b.build]);
  const slug = useApp((s) => s.chosenVariant[b.build]);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (ready && listed === undefined) void store.getState().loadVariants(b.build);
  }, [ready, listed, store, b.build]);
  if (!ready || listed === undefined) return null;
  if (listed.loading) {
    return (
      <p className="text-note text-muted-foreground" role="status">
        Loading variants…
      </p>
    );
  }
  const entries = listed.entries;
  const current = chosenEntry(entries, slug);
  if (current === undefined) return null;
  const langs = languagesOf(current).join(", ");
  const own = buildMark(b.trial);
  return (
    <div
      className="flex flex-col gap-1.5"
      data-chosen-variant={current.slug ?? ""}
      data-chosen-reference={current.reference}
    >
      <SectionLabel asChild>
        <span>Variant</span>
      </SectionLabel>
      <div className="flex flex-wrap items-start gap-3">
        <span className="flex min-w-0 flex-1 basis-72 flex-col gap-0.5 text-body" aria-label="The variant built">
          <span>
            <span className="font-medium">{variantName(current)}</span>
            {langs !== "" && langs !== variantName(current) ? ` — ${langs}` : ""}
          </span>
          {/* of a version no build registers or a build being brought up, every variant carries the build's mark (the
              card says why) */}
          <span
            className={cn("text-body", current.reference && own === null ? "text-muted-foreground" : "text-warning")}
          >
            {own !== null
              ? `${current.reference ? "its model's reference variant, " : ""}${own.mark}`
              : current.reference
                ? TRIALLED
                : NOT_TRIALLED}
          </span>
          {current.kind === "operator" ? (
            <span className="text-body text-muted-foreground">{OPERATOR_WORDS}</span>
          ) : null}
          {needs !== null ? (
            <span className="text-body wrap-anywhere" role="status" data-variant-needs="">
              Still needed: {needs}.
            </span>
          ) : null}
        </span>
        {can && entries.length > 1 ? (
          <Button
            variant="outline"
            size="sm"
            aria-expanded={open}
            onClick={() => {
              setOpen(!open);
            }}
          >
            Change ({entries.length})
          </Button>
        ) : null}
      </div>
      {open ? (
        <List
          entries={entries}
          current={current}
          choose={(e, close) => {
            store.getState().chooseVariant(b.build, e.reference ? null : (e.slug ?? null));
            if (close) setOpen(false);
          }}
          trial={b.trial}
        />
      ) : null}
    </div>
  );
}
