// SPDX-License-Identifier: MPL-2.0
// A section of `facts.yaml` folded under its title and counts: each cell a name and its statements, the name its
// title, its key, the type it is inherited from and the inventory items it names. The names' column is a form label's
// width, never a long name's; on a narrow page each name stands over its statements.

import type { ReactNode } from "react";

import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";
import { KeyValue, KeyValueGrid, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { cn } from "@ngfxe/ui-kit/utils";

import { href } from "../../../model/routes.ts";
import type { Fact } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import { Link } from "../../../shared/ui/Link.tsx";
import { LINK } from "../../../shared/ui/links.ts";
import { ItemLink, NotRecorded } from "../../parts/index.ts";
import { Statements } from "./Statements.tsx";

/** A cell of the Facts tab: its schema title, its statements, and the type it is inherited from. */
export interface FactCell {
  key: string;
  title: string;
  statements: Fact[];
  from: string | null;
}

export function FactSection({
  section,
  title,
  all,
  cells,
  self,
  itemsOf,
  focus,
  open,
  onToggle,
}: {
  section: string;
  title: string;
  /** Every cell of the section, for its counts. */
  all: readonly FactCell[];
  /** The cells shown (those a search finds). */
  cells: readonly FactCell[];
  self: string;
  /** The inventory items each cell names, by its id (`parts.display`). */
  itemsOf: ReadonlyMap<string, readonly string[]>;
  /** The element a marker leads to, marked. */
  focus: string | null;
  open: boolean;
  onToggle: (open: boolean) => void;
}): ReactNode {
  const statements = all.reduce((n, c) => n + c.statements.length, 0);
  const unknown = all.filter((c) => c.statements.length > 0 && c.statements.every((x) => x.value === null)).length;
  const inherited = all.filter((c) => c.from !== null).length;
  const counts = [
    count(all.length, "cell"),
    count(statements, "statement"),
    unknown > 0 ? `${unknown} unknown` : null,
    inherited > 0 ? `${inherited} inherited` : null,
  ].filter((x) => x !== null);
  return (
    <Collapsible
      variant="box"
      data-section={section}
      open={open}
      onToggle={(e) => {
        if (e.currentTarget.open !== open) onToggle(e.currentTarget.open);
      }}
      summary={
        <span className="flex min-w-0 flex-1 flex-wrap items-baseline justify-between gap-x-3">
          <span className="font-strong">{title}</span>
          <span className="text-note text-muted-foreground tabular-nums">{counts.join(" · ")}</span>
        </span>
      }
    >
      <div className="border-t">
        <KeyValueGrid className="grid-cols-1 @3xl:grid-cols-[var(--spacing-form-label)_minmax(0,1fr)]">
          {cells.map((c) => {
            const id = `${section}.${c.key}`;
            const items = itemsOf.get(id) ?? [];
            const label = (
              <span className="flex min-w-0 flex-col gap-0.5">
                <span>{c.title}</span>
                <span className="font-mono text-note wrap-anywhere">{c.key}</span>
                {c.from !== null ? (
                  <span className="text-note">
                    inherited from{" "}
                    <Link to={href.product(c.from)} className={LINK}>
                      {c.from}
                    </Link>
                  </span>
                ) : null}
                {items.length > 0 ? (
                  <span className="flex flex-col gap-0.5 text-note" data-parts="">
                    {items.map((item) => (
                      <ItemLink key={item} id={item} className="truncate" />
                    ))}
                  </span>
                ) : null}
              </span>
            );
            return (
              <div
                key={c.key}
                id={`cell-${id}`}
                tabIndex={-1}
                data-cell={id}
                data-from={c.from ?? undefined}
                className={cn(
                  "col-span-full grid scroll-mt-4 grid-cols-subgrid border-b px-4 py-2 outline-none last:border-b-0",
                  focus === `cell-${id}` && "bg-selected",
                )}
              >
                <KeyValueList layout="shared">
                  <KeyValue label={label} className="gap-y-1">
                    {c.statements.length === 0 ? <NotRecorded /> : <Statements statements={c.statements} self={self} />}
                  </KeyValue>
                </KeyValueList>
              </div>
            );
          })}
        </KeyValueGrid>
      </div>
    </Collapsible>
  );
}
