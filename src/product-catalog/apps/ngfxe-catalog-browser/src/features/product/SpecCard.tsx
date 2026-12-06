// SPDX-License-Identifier: MPL-2.0
// A product type's specification: the phone as sold, then its place on sale, as names and values in one name column. A
// variant shows its model's cells with its own over them; where the sources differ, the other statements unfold.

import { TriangleAlertIcon } from "lucide-react";
import { type ReactNode, useState } from "react";

import { Caption } from "@ngfxe/ui-kit/components/form-row";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { KeyValue, KeyValueGrid, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";

import { type Phone, type ShownCell, known } from "../../model/account.ts";
import { rowsOf } from "../../model/facts.ts";
import { SPEC_KEYS, humanize } from "../../model/fields.ts";
import { FACTS } from "../../model/generated/schema.ts";
import type { Fact } from "../../model/wire.ts";
import { count } from "../../model/words.ts";
import { Section } from "../../shared/ui/Section.tsx";
import { EvidenceTag, RichText } from "../parts/index.ts";
import { Inherited } from "./Inherited.tsx";
import { type Cite, Markers } from "./Markers.tsx";

/** The specification's rows of the schema. */
const SPEC = rowsOf(FACTS, "spec");
/** The first cell of the phone on sale; the cells before it are the phone as sold. */
const ON_SALE = "price";

/** A statement's text with its markers; an unknown as "unknown" and its tag, its note under it. */
function Said({ s, phone, cite, from }: { s: Fact; phone: Phone; cite: Cite; from: string | null }): ReactNode {
  if (s.value === null) {
    return (
      <>
        <span className="text-muted-foreground">unknown</span> <EvidenceTag evidence={s.evidence} />
        {s.note !== undefined ? <span className="block text-note text-muted-foreground">{s.note}</span> : null}
      </>
    );
  }
  return (
    <>
      <RichText text={s.value} self={phone.id} />
      <Markers source={s.source} phone={phone} cite={cite} from={from} />
    </>
  );
}

function SpecRow({ cell, phone, cite }: { cell: ShownCell; phone: Phone; cite: Cite }): ReactNode {
  const [open, setOpen] = useState(false);
  const [first] = cell.statements;
  const several = cell.statements.length > 1;
  const own = phone.spec.sameAs !== null && cell.from === null;
  return (
    <KeyValue
      label={SPEC.find((f) => f.key === cell.key)?.title ?? humanize(cell.key)}
      data-spec={cell.key}
      data-from={cell.from ?? undefined}
      data-differs={several ? "true" : undefined}
    >
      {first === undefined ? (
        <>
          <span className="text-muted-foreground">unknown</span> <EvidenceTag evidence="[U]" />
        </>
      ) : (
        <Said s={first} phone={phone} cite={cite} from={cell.from} />
      )}
      {own || several ? (
        <span className="mt-0.5 flex flex-wrap items-center gap-x-3">
          {own ? <Caption>Its own</Caption> : null}
          {several ? (
            <button
              type="button"
              aria-expanded={open}
              onClick={() => setOpen(!open)}
              className={interactive({ focus: "apart", hit: "text", icon: "none" })}
            >
              <Caption tone="warning" icon={<TriangleAlertIcon />}>
                Sources differ
              </Caption>
            </button>
          ) : null}
        </span>
      ) : null}
      {several && open ? (
        <ol className="mt-1 flex flex-col gap-1 text-note" data-testid="statements">
          {cell.statements.map((s, i) => (
            <li key={i}>
              <span className="text-muted-foreground">{i === 0 ? "published: " : "beside it: "}</span>
              <Said s={s} phone={phone} cite={cite} from={cell.from} /> <EvidenceTag evidence={s.evidence} />
              {s.note !== undefined && s.value !== null ? (
                <span className="block text-muted-foreground">{s.note}</span>
              ) : null}
            </li>
          ))}
        </ol>
      ) : null}
    </KeyValue>
  );
}

/** The specification: every cell the schema asks for, an optional one only where stated. */
export function SpecCard({ phone, cite }: { phone: Phone; cite: Cite }): ReactNode {
  const cells = SPEC_KEYS.map(
    (key): ShownCell => phone.spec.cells.find((c) => c.key === key) ?? { key, statements: [], from: null },
  ).filter((c) => c.statements.length > 0 || SPEC.find((f) => f.key === c.key)?.req !== "may");
  const sameAs = phone.spec.sameAs;
  const own = cells.filter((c) => c.from === null && c.statements.length > 0).length;
  const split = cells.findIndex((c) => c.key === ON_SALE);
  const groups = split < 0 ? [cells] : [cells.slice(0, split), cells.slice(split)];
  return (
    <Section
      title="Specification"
      data-testid="spec"
      note={
        sameAs !== null ? (
          <>
            Inherited from <Inherited id={sameAs} /> · {count(own, "cell")} its own
          </>
        ) : undefined
      }
    >
      {cells.some(known) ? (
        <KeyValueGrid>
          {groups.map((group, i) => [
            i > 0 ? (
              // the same head and the same gap to its first row as the specification's own
              <SectionHead key={`head-${i}`} level="h4" className="mt-3 mb-2">
                On sale
              </SectionHead>
            ) : null,
            <KeyValueList key={`list-${i}`} layout="shared">
              {group.map((cell) => (
                <SpecRow key={cell.key} cell={cell} phone={phone} cite={cite} />
              ))}
            </KeyValueList>,
          ])}
        </KeyValueGrid>
      ) : (
        <p className="text-body text-muted-foreground" data-testid="spec-unwritten">
          Not written yet: its {cells.length} cells are unknown <EvidenceTag evidence="[U]" />.
          {phone.missing.length > 0 ? ` Reading ${phone.missing.join(", ")}…` : ""}
        </p>
      )}
    </Section>
  );
}
