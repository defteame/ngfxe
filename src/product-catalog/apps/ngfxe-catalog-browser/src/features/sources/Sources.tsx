// SPDX-License-Identifier: MPL-2.0
// The catalog's sources (`sources.yaml`): every source a statement cites by id, grouped by kind. A cited id links to
// its entry (`/sources#census:dct4`), which the page scrolls to, marks and focuses. On a narrow page an id stands over
// its entry.

import { ExternalLinkIcon } from "lucide-react";
import { type ReactNode, useEffect } from "react";

import { KeyValue, KeyValueGrid, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { cn } from "@ngfxe/ui-kit/utils";

import { type Route, href } from "../../model/routes.ts";
import type { PublicSource } from "../../model/wire.ts";
import { count } from "../../model/words.ts";
import { useLookups } from "../../store/hooks.ts";
import { Empty } from "../../shared/ui/Empty.tsx";
import { Link } from "../../shared/ui/Link.tsx";
import { Page } from "../../shared/ui/Page.tsx";
import { PageHead } from "../../shared/ui/PageHead.tsx";
import { Section } from "../../shared/ui/Section.tsx";
import { BAND, LINK } from "../../shared/ui/links.ts";
import { RichText } from "../parts/index.ts";

/** An address outside, opened in a new tab. */
function Out({ to, label }: { to: string; label: string }): ReactNode {
  return (
    <span className="text-note">
      <span className="text-muted-foreground">{label} </span>
      <TextLink
        href={to}
        target="_blank"
        rel="noreferrer noopener"
        className={cn(BAND, "inline-flex items-center gap-1 break-all")}
      >
        {to}
        <ExternalLinkIcon aria-hidden="true" className="size-icon-xs shrink-0" />
      </TextLink>
    </span>
  );
}

/** A source: its publisher and title, when it was published and read, the types it names, its description and
 *  addresses. */
function Entry({ s, marked }: { s: PublicSource; marked: boolean }): ReactNode {
  const lookups = useLookups();
  const label = <span className="font-mono break-all">{s.id}</span>;
  const when = [s.date !== null ? `of ${s.date}` : null, s.read !== null ? `read on ${s.read}` : null].filter(
    (x) => x !== null,
  );
  return (
    <div
      id={s.id}
      tabIndex={-1}
      data-source={s.id}
      className={cn(
        "col-span-full -mx-2 grid scroll-mt-4 grid-cols-subgrid rounded-md px-2 py-1.5 outline-none",
        marked && "bg-selected",
      )}
    >
      <KeyValueList layout="shared">
        <KeyValue label={label} className="@max-xl/page:gap-y-0.5">
          <span className="flex min-w-0 flex-col gap-0.5">
            <span>
              {s.publisher !== null ? <span className="font-strong">{s.publisher} — </span> : null}
              {s.title}
            </span>
            {when.length > 0 ? <span className="text-note text-muted-foreground">{when.join(" · ")}</span> : null}
            {s.designators.length > 0 ? (
              <span className="flex flex-wrap gap-x-2 text-note">
                {s.designators.map((d) => {
                  const id = lookups.designators.get(d.toUpperCase());
                  return id !== undefined ? (
                    <Link key={d} to={href.product(id)} className={cn(LINK, "font-mono")}>
                      {d}
                    </Link>
                  ) : (
                    <span key={d} className="font-mono text-muted-foreground">
                      {d}
                    </span>
                  );
                })}
              </span>
            ) : null}
            {s.description !== null ? (
              <span className="text-note text-muted-foreground">
                <RichText text={s.description} />
              </span>
            ) : null}
            {s.url !== null ? <Out to={s.url} label="At" /> : null}
            {s.archived !== null ? <Out to={s.archived} label="Read in the archive's capture:" /> : null}
          </span>
        </KeyValue>
      </KeyValueList>
    </div>
  );
}

export function Sources({ route }: { route: Extract<Route, { page: "sources" }> }): ReactNode {
  const lookups = useLookups();
  const target = route.anchor;
  const { kinds, sources } = lookups.index.sources;
  useEffect(() => {
    if (target === null) return;
    const el = document.getElementById(target);
    if (el !== null) {
      el.scrollIntoView({ block: "start" });
      el.focus({ preventScroll: true });
    }
  }, [target]);
  if (sources.length === 0) {
    return (
      <Page name="sources">
        <PageHead title="Sources" />
        <Empty title="No sources">
          The catalog lists none: <code>sources.yaml</code> is missing or empty.
        </Empty>
      </Page>
    );
  }
  const known = new Set(kinds.map((k) => k.kind));
  const groups = [
    ...kinds,
    ...[...new Set(sources.map((s) => s.kind))].filter((k) => !known.has(k)).map((kind) => ({ kind, description: "" })),
  ];
  return (
    <Page name="sources">
      <PageHead
        title="Sources"
        note={count(sources.length, "source")}
        sub={
          <>
            Every source a statement cites by its id, listed once in <code>sources.yaml</code>. What follows an id in a
            statement names the part, the set and page, or the row.
          </>
        }
      />
      <div className="flex flex-col gap-page-gap" data-testid="sources">
        {groups.map(({ kind, description }) => {
          const list = sources.filter((s) => s.kind === kind);
          return list.length === 0 ? null : (
            <Section
              key={kind}
              title={`${kind} (${list.length})`}
              note={description === "" ? undefined : <RichText text={description} />}
              data-kind={kind}
            >
              <KeyValueGrid className="@max-xl/page:grid-cols-1">
                {list.map((s) => (
                  <Entry key={s.id} s={s} marked={s.id === target} />
                ))}
              </KeyValueGrid>
            </Section>
          );
        })}
      </div>
    </Page>
  );
}
