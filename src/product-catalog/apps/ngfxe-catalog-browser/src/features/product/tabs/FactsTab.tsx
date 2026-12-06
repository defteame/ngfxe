// SPDX-License-Identifier: MPL-2.0
// A product type's Facts tab: a search over its statements, what their tags mean, its short readings, then each section
// of `facts.yaml` folded, in the files' order and with the schema's titles. A cell a marker leads to opens its section.

import { type ReactNode, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Input } from "@ngfxe/ui-kit/components/form";

import type { Phone, ShownCell } from "../../../model/account.ts";
import { factsOf, map, maps, sectionRows, strs, text } from "../../../model/facts.ts";
import { humanize, sectionTitle } from "../../../model/fields.ts";
import { SECTIONS } from "../../../model/generated/schema.ts";
import type { ProductDetail, ProductRow } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import { EvidenceMeanings } from "./EvidenceMeanings.tsx";
import { type FactCell, FactSection } from "./FactSection.tsx";
import { Readings } from "./Readings.tsx";

/** Each section's cells as the tab shows them: the account and the specification through `same_as`, the others as the
 *  file has them. A cell with no statement drops out (`same_as` among them); an empty `notable` stays. */
function sectionsOf(detail: ProductDetail, phone: Phone) {
  const facts = detail.facts ?? {};
  const shown = (section: string): ShownCell[] | null =>
    section === "about" ? phone.about.cells : section === "spec" ? phone.spec.cells : null;
  return SECTIONS.map((section) => {
    const fields = sectionRows(section);
    const raw =
      shown(section) ??
      Object.entries(map(facts[section])).map(([key, cell]) => ({ key, statements: factsOf(cell), from: null }));
    const all: FactCell[] = raw
      .map((c) => ({ ...c, title: fields.find((f) => f.key === c.key)?.title ?? humanize(c.key) }))
      .filter((c) => c.statements.length > 0 || c.key === "notable");
    return { section, title: sectionTitle(section), all };
  });
}

export function FactsTab({
  detail,
  row,
  phone,
  focus,
}: {
  detail: ProductDetail;
  row: ProductRow;
  phone: Phone;
  /** The element a marker leads to: its section opens. */
  focus: string | null;
}): ReactNode {
  const [find, setFind] = useState("");
  const [opened, setOpened] = useState<ReadonlySet<string>>(() => new Set(["readings"]));
  const needle = find.trim().toLowerCase();
  const focusSection = focus?.startsWith("cell-") === true ? (focus.slice(5).split(".")[0] ?? null) : null;
  // the inventory items each cell names, by the hardware list's `from`
  const itemsOf = new Map<string, string[]>();
  for (const use of maps(detail.facts?.hardware)) {
    for (const cell of strs(use.from)) itemsOf.set(cell, [...(itemsOf.get(cell) ?? []), text(use.item)]);
  }
  const matches = (c: FactCell) =>
    needle === "" ||
    c.title.toLowerCase().includes(needle) ||
    c.key.includes(needle) ||
    c.statements.some((s) =>
      `${s.value ?? "unknown"}\n${s.note ?? ""}\n${s.source ?? ""}\n${s.evidence}`.toLowerCase().includes(needle),
    );
  const sections = sectionsOf(detail, phone)
    .map((s) => ({ ...s, cells: s.all.filter(matches) }))
    .filter((s) => s.cells.length > 0);
  const statements = sections.flatMap((s) => s.cells.flatMap((c) => c.statements));
  const inherited = sections.reduce(
    (n, s) => n + s.cells.reduce((m, c) => m + (c.from === null ? 0 : c.statements.length), 0),
    0,
  );
  const tags = new Set(statements.flatMap((s) => s.evidence.split(" ")));
  const isOpen = (id: string) => needle !== "" || opened.has(id) || focusSection === id;
  const toggle = (id: string, open: boolean) =>
    setOpened((before) => {
      const next = new Set(before);
      if (open) next.add(id);
      else next.delete(id);
      return next;
    });
  const allIds = ["readings", ...sections.map((s) => s.section)];
  const everyOpen = allIds.every((id) => opened.has(id));
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <Input
          aria-label="Find in the facts"
          placeholder="Find a word, a tag, a source"
          value={find}
          onChange={(e) => setFind(e.target.value)}
          className="max-w-sm"
        />
        <span className="text-note text-muted-foreground tabular-nums">
          {count(statements.length, "statement")}
          {inherited > 0 ? `, ${inherited} inherited` : ""}
        </span>
        <Button
          variant="outline"
          className="ml-auto"
          onClick={() => setOpened(everyOpen ? new Set() : new Set(allIds))}
        >
          {everyOpen ? "Fold all" : "Unfold all"}
        </Button>
      </div>
      <EvidenceMeanings tags={tags} />
      {needle === "" ? <Readings row={row} open={isOpen("readings")} onToggle={(o) => toggle("readings", o)} /> : null}
      {sections.map((s) => (
        <FactSection
          key={s.section}
          section={s.section}
          title={s.title}
          all={s.all}
          cells={s.cells}
          self={detail.id}
          itemsOf={itemsOf}
          focus={focus}
          open={isOpen(s.section)}
          onToggle={(o) => toggle(s.section, o)}
        />
      ))}
      {sections.length === 0 ? (
        <Empty variant="row">
          {needle === "" ? "This product type's facts.yaml could not be read." : `No fact holds “${find.trim()}”.`}
        </Empty>
      ) : null}
    </div>
  );
}
