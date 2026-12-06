// SPDX-License-Identifier: MPL-2.0
// A product type's account: its paragraphs in the schema's order, a variant's own first, then its model's; the
// unwritten ones named in a line.

import type { ReactNode } from "react";

import { Caption } from "@ngfxe/ui-kit/components/form-row";

import { type Phone, known } from "../../model/account.ts";
import { rowsOf } from "../../model/facts.ts";
import { humanize } from "../../model/fields.ts";
import { FACTS } from "../../model/generated/schema.ts";
import { Section } from "../../shared/ui/Section.tsx";
import { EvidenceTag, RichText } from "../parts/index.ts";
import { Inherited } from "./Inherited.tsx";
import { type Cite, Markers } from "./Markers.tsx";

/** The account's rows of the schema. */
const ABOUT = rowsOf(FACTS, "about");

export function Account({ phone, cite }: { phone: Phone; cite: Cite }): ReactNode {
  const title = (key: string) => ABOUT.find((f) => f.key === key)?.title ?? humanize(key);
  const paragraphs = phone.about.cells.filter((c) => c.key !== "notable");
  const written = paragraphs.filter(known);
  const unwritten = paragraphs.filter((c) => !known(c));
  const sameAs = phone.about.sameAs;
  return (
    <Section
      title="About"
      data-testid="account"
      note={
        sameAs !== null ? (
          <span data-testid="inherited">
            This type&rsquo;s own paragraph, then the account of <Inherited id={sameAs} />, which it inherits.
            {phone.missing.includes(sameAs) ? ` Reading ${sameAs}…` : ""}
          </span>
        ) : undefined
      }
    >
      <div className="flex max-w-prose flex-col gap-3 text-body text-pretty">
        {written.map((c) =>
          c.statements.map((s, i) =>
            s.value === null ? null : (
              <p key={`${c.key}-${i}`} data-about={c.key} data-from={c.from ?? undefined}>
                {c.key === "variant" ? <Caption className="mr-2">This type</Caption> : null}
                <RichText text={s.value} self={phone.id} />
                <Markers source={s.source} phone={phone} cite={cite} from={c.from} />
              </p>
            ),
          ),
        )}
        {written.length === 0 ? (
          <p className="text-muted-foreground" data-testid="account-unwritten">
            Not written yet: the account&rsquo;s paragraphs are unknown <EvidenceTag evidence="[U]" />.
          </p>
        ) : unwritten.length > 0 ? (
          <p className="text-note text-muted-foreground" data-testid="account-unwritten">
            Not written yet: {unwritten.map((c) => title(c.key)).join(", ")} <EvidenceTag evidence="[U]" />
          </p>
        ) : null}
      </div>
    </Section>
  );
}
