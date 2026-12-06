// SPDX-License-Identifier: MPL-2.0
// A product type's notable facts, each with its evidence tag and its markers.

import type { ReactNode } from "react";

import type { Phone } from "../../model/account.ts";
import { Section } from "../../shared/ui/Section.tsx";
import { EvidenceTag, RichText } from "../parts/index.ts";
import { Inherited } from "./Inherited.tsx";
import { type Cite, Markers } from "./Markers.tsx";

export function Notable({ phone, cite }: { phone: Phone; cite: Cite }): ReactNode {
  const cell = phone.about.cells.find((c) => c.key === "notable");
  const facts = (cell?.statements ?? []).filter((s) => s.value !== null);
  const from = cell?.from ?? null;
  return (
    <Section
      title="Notable"
      data-testid="notable"
      note={
        from !== null ? (
          <>
            Inherited from <Inherited id={from} />
          </>
        ) : undefined
      }
    >
      {facts.length === 0 ? (
        <p className="text-body text-muted-foreground">No notable facts yet.</p>
      ) : (
        <ul className="flex flex-col text-body">
          {facts.map((s, i) => (
            <li
              key={i}
              className="grid grid-cols-[4.5rem_minmax(0,1fr)] gap-x-3 border-b py-2 first:pt-0 last:border-b-0"
              data-notable={i}
            >
              <span>
                <EvidenceTag evidence={s.evidence} />
              </span>
              <span className="min-w-0 text-pretty">
                <RichText text={s.value ?? ""} self={phone.id} />
                <Markers source={s.source} phone={phone} cite={cite} from={from} />
                {s.note !== undefined ? (
                  <span className="mt-0.5 block text-note text-muted-foreground">{s.note}</span>
                ) : null}
              </span>
            </li>
          ))}
        </ul>
      )}
    </Section>
  );
}
