// SPDX-License-Identifier: MPL-2.0
// A product type's Questions tab: the readings that disagree, the questions still open and what would close them, the
// reading's remarks, and the cells that hold nothing but unknowns.

import type { ReactNode } from "react";

import { ActionList, ActionRow } from "@ngfxe/ui-kit/components/list";
import { Badge } from "@ngfxe/ui-kit/components/badge";
import { StatusBadge } from "@ngfxe/ui-kit/components/status";

import { factsOf, map, maps, str, strs, text } from "../../../model/facts.ts";
import { type ProductDetail, type ProductRow, cellOf } from "../../../model/wire.ts";
import { Section } from "../../../shared/ui/Section.tsx";
import { RichText } from "../../parts/index.ts";
import { Statements } from "./Statements.tsx";

/** What each kind of conflict sets against what. */
const KIND: Readonly<Record<string, string>> = {
  record: "The documents against the research record: a correction of the record",
  documents: "Nokia's documents against each other: both readings are kept",
  firmware: "The images against the record or the documents",
};

/** A labelled line of a conflict or a question. */
function Said({ label, value, self }: { label: string; value: string; self: string }): ReactNode {
  return (
    <span className="block">
      <span className="text-note text-muted-foreground">{label} </span>
      <RichText text={value} self={self} />
    </span>
  );
}

export function QuestionsTab({ detail, row }: { detail: ProductDetail; row: ProductRow }): ReactNode {
  const open = map(detail.facts?.open_questions);
  const conflicts = maps(open.conflicts);
  const questions = maps(open.questions);
  const remarks = factsOf(open.remarks);
  const unknown = strs(cellOf(row, "unknown_cells"));
  const self = detail.id;
  const none = <p className="text-body text-muted-foreground">None.</p>;
  return (
    <div className="flex flex-col gap-page-gap">
      <Section title="Conflicts" note="Readings that disagree; both are kept">
        {conflicts.length === 0 ? (
          none
        ) : (
          <ActionList>
            {conflicts.map((c, i) => {
              const info = (
                <span className="flex min-w-0 flex-col gap-1 text-body break-words">
                  <span className="flex flex-wrap items-center gap-2">
                    <span className="font-mono text-note">{text(c.about)}</span>
                    <Badge variant="outline">{text(c.kind)}</Badge>
                  </span>
                  {KIND[text(c.kind)] !== undefined ? (
                    <span className="text-note text-muted-foreground">{KIND[text(c.kind)]}</span>
                  ) : null}
                  {str(c.record) !== null ? <Said label="The record:" value={text(c.record)} self={self} /> : null}
                  <Said label="The finding:" value={text(c.finding)} self={self} />
                  <span className="text-note text-muted-foreground">{text(c.source)}</span>
                </span>
              );
              return <ActionRow key={i} data-conflict={text(c.about)} info={info} />;
            })}
          </ActionList>
        )}
      </Section>
      <Section title="Questions" note="What stays open, and what would close it">
        {questions.length === 0 ? (
          none
        ) : (
          <ActionList>
            {questions.map((q, i) => {
              const answered = q.closes_by === "answered";
              const info = (
                <span className="flex min-w-0 flex-col gap-1 text-body break-words">
                  <span>
                    <StatusBadge tone={answered ? "quiet" : "warn"}>
                      {answered ? "Answered" : `Closes by: ${text(q.closes_by)}`}
                    </StatusBadge>
                  </span>
                  <RichText text={text(q.question)} self={self} />
                  {str(q.answer) !== null ? (
                    <Said label={answered ? "The answer:" : "Found since:"} value={text(q.answer)} self={self} />
                  ) : null}
                  <span className="text-note text-muted-foreground">{text(q.source)}</span>
                </span>
              );
              return <ActionRow key={i} info={info} />;
            })}
          </ActionList>
        )}
      </Section>
      {remarks.length > 0 ? (
        <Section title="Remarks">
          <Statements statements={remarks} self={self} />
        </Section>
      ) : null}
      <Section title="Cells of unknowns only">
        {unknown.length === 0 ? (
          none
        ) : (
          <p className="flex flex-wrap gap-1.5">
            {unknown.map((cell) => (
              <Badge key={cell} variant="outline">
                <span className="font-mono">{cell}</span>
              </Badge>
            ))}
          </p>
        )}
      </Section>
    </div>
  );
}
