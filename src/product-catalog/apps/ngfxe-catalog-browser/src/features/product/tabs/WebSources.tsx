// SPDX-License-Identifier: MPL-2.0
// What a product type's account and specification cite, numbered as their markers are: the web sources, the sources
// named in words, and the catalog's own cells.

import { ExternalLinkIcon } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

import type { Marker, Phone } from "../../../model/account.ts";
import { formatPartialDate } from "../../../model/dates.ts";
import { Section } from "../../../shared/ui/Section.tsx";
import { LINK } from "../../../shared/ui/links.ts";
import { EvidenceTag, RichText } from "../../parts/index.ts";
import { type Cite, markerHref } from "../Markers.tsx";

/** An address outside, opened in a new tab. */
function Out({ to }: { to: string }): ReactNode {
  return (
    <a
      href={to}
      target="_blank"
      rel="noreferrer noopener"
      className={cn(LINK, "inline-flex items-center gap-1 break-all")}
    >
      {to}
      <ExternalLinkIcon aria-hidden="true" className="size-icon-xs shrink-0" />
    </a>
  );
}

/** A numbered entry: its number, then what it is. */
function Entry({
  id,
  n,
  marked,
  children,
  ...data
}: {
  id?: string;
  n: ReactNode;
  marked: boolean;
  children: ReactNode;
} & Record<`data-${string}`, string | number>): ReactNode {
  return (
    <li
      {...(id === undefined ? {} : { id, tabIndex: -1 })}
      {...data}
      className={cn(
        "grid scroll-mt-4 grid-cols-[2rem_minmax(0,1fr)] gap-x-2 border-b py-2 outline-none first:pt-0 last:border-b-0",
        marked && "bg-selected",
      )}
    >
      <span className="font-mono text-note text-muted-foreground tabular-nums">{n}</span>
      <div className="flex min-w-0 flex-col gap-0.5 text-body">{children}</div>
    </li>
  );
}

export function WebSources({
  phone,
  self,
  focus,
  cite,
}: {
  phone: Phone;
  self: string;
  focus: string | null;
  cite: Cite;
}): ReactNode {
  const { web, others, cells } = phone.citations;
  const catalogMarker = (cell: string): Marker => ({ label: "C", target: cell, kind: "catalog", words: cell });
  return (
    <Section title="Cited" note="Each read with a generic User-Agent; this page fetches none of them.">
      {web.length === 0 && others.length === 0 && cells.length === 0 ? (
        <p className="text-body text-muted-foreground" data-testid="web-sources">
          None yet: the account and the specification are not written (their cells are unknown{" "}
          <EvidenceTag evidence="[U]" />
          ), and <span className="font-mono">sources.web</span> is empty.
        </p>
      ) : (
        <ol className="flex flex-col" data-testid="web-sources">
          {web.map((w, i) => (
            <Entry
              key={w.key}
              id={`source-${w.key}`}
              n={i + 1}
              marked={focus === `source-${w.key}`}
              data-source={w.key}
            >
              <span>
                <span className="font-strong">{w.publisher}</span> — {w.title}
              </span>
              <span className="text-note text-muted-foreground">
                <span className="font-mono">{w.key}</span> · {w.kind}
                {w.date !== null ? ` · of ${formatPartialDate(w.date)}` : ""} · read on {w.read}
                {w.from !== null ? ` · ${w.from}'s, which this type inherits` : ""}
              </span>
              <span className="text-note">
                <Out to={w.url} />
              </span>
              {w.archived !== null ? (
                <span className="text-note">
                  <span className="text-muted-foreground">Read in the archive&rsquo;s capture: </span>
                  <Out to={w.archived} />
                </span>
              ) : null}
            </Entry>
          ))}
          {others.map((t, i) => {
            const n = web.length + i + 1;
            return (
              <Entry key={t} id={`source-${n}`} n={n} marked={focus === `source-${n}`} data-source={n}>
                <span>
                  <RichText text={t} self={self} />
                </span>
                <span className="text-note text-muted-foreground">Named in words, not in sources.web</span>
              </Entry>
            );
          })}
          {cells.length > 0 ? (
            <Entry n="C" marked={false} data-source="C">
              <span>
                The catalog&rsquo;s own cells, read in Nokia&rsquo;s documents and the firmware:{" "}
                {cells.map((c, i) => (
                  <span key={c}>
                    {i > 0 ? ", " : ""}
                    <a
                      href={markerHref(phone.id, catalogMarker(c))}
                      onClick={(e) => {
                        e.preventDefault();
                        cite(catalogMarker(c));
                      }}
                      className={cn(LINK, "font-mono text-note")}
                    >
                      {c}
                    </a>
                  </span>
                ))}
              </span>
            </Entry>
          ) : null}
        </ol>
      )}
    </Section>
  );
}
