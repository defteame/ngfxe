// SPDX-License-Identifier: MPL-2.0
// A choice of fields, in the order shown: a table's columns, or what a card says. A search narrows the fields; each is
// a check under its group's label with its note, and the ones shown move up and down by their buttons.

import { ArrowDownIcon, ArrowUpIcon } from "lucide-react";
import { type ReactNode, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Input } from "@ngfxe/ui-kit/components/form";
import { CheckRow } from "@ngfxe/ui-kit/components/form-row";
import { RowIconButton } from "@ngfxe/ui-kit/components/list";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import type { FieldDef } from "../../../model/fields.ts";
import { fieldGroups } from "./fieldGroups.ts";

/** Choices besides the fields (a card's badges), listed first under their own label. */
export interface ExtraChoices {
  title: string;
  items: readonly { id: string; title: string }[];
}

/** A field's note under its title: what it holds, and whether this app reads it from the catalog's words. */
function noteOf(def: FieldDef): string | undefined {
  const note = [def.note ?? "", def.origin === "browser" ? "Read by this app" : ""].filter((s) => s !== "").join(" · ");
  return note === "" ? undefined : note;
}

export function ColumnsDialog({
  open,
  onClose,
  title,
  fields,
  chosen,
  onChange,
  extra,
  usual,
  onUsual,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  fields: readonly FieldDef[];
  /** The ids shown, in order. */
  chosen: readonly string[];
  onChange: (ids: string[]) => void;
  extra?: ExtraChoices | undefined;
  /** The button that puts back the usual choice ("Usual columns"). */
  usual: string;
  onUsual: () => void;
}): ReactNode {
  const [find, setFind] = useState("");
  const needle = find.trim().toLowerCase();
  const matches = (words: string) => needle === "" || words.toLowerCase().includes(needle);
  const shown = fields.filter((f) => matches(`${f.title} ${f.id} ${f.group}`));
  const extras = extra?.items.filter((x) => matches(`${x.title} ${extra.title}`)) ?? [];
  const titleOf = (id: string) =>
    fields.find((f) => f.id === id)?.title ?? extra?.items.find((x) => x.id === id)?.title ?? id;
  const toggle = (id: string, on: boolean) => onChange(on ? [...chosen, id] : chosen.filter((x) => x !== id));
  const move = (id: string, by: number) => {
    const at = chosen.indexOf(id);
    const to = at + by;
    if (at < 0 || to < 0 || to >= chosen.length) return;
    const next = [...chosen];
    next.splice(at, 1);
    next.splice(to, 0, id);
    onChange(next);
  };
  const check = (id: string, words: string, note?: string) => (
    <CheckRow
      key={id}
      data-field={id}
      checked={chosen.includes(id)}
      onCheckedChange={(on) => toggle(id, on === true)}
      {...(note === undefined ? {} : { note })}
    >
      {words}
    </CheckRow>
  );
  const close = () => {
    setFind("");
    onClose();
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      title={title}
      size="form"
      footerStart={
        <Button variant="ghost" onClick={onUsual}>
          {usual}
        </Button>
      }
      footer={<Button onClick={close}>Done</Button>}
    >
      <div className="flex flex-col gap-4" data-testid="fields-dialog">
        <Input
          type="search"
          aria-label="Find a field"
          placeholder={`Find among ${fields.length} fields`}
          value={find}
          onChange={(e) => setFind(e.target.value)}
        />
        {needle === "" && chosen.length > 1 ? (
          <section className="flex flex-col gap-1">
            <SectionLabel>Shown, in this order</SectionLabel>
            <ol className="flex flex-col">
              {chosen.map((id, i) => (
                <li key={id} data-order={id} className="flex min-h-input items-center gap-2 text-body">
                  <span className="w-6 shrink-0 text-right text-note text-muted-foreground tabular-nums">{i + 1}</span>
                  <span className="min-w-0 flex-1 truncate" title={titleOf(id)}>
                    {titleOf(id)}
                  </span>
                  <RowIconButton label={`Move ${titleOf(id)} up`} disabled={i === 0} onClick={() => move(id, -1)}>
                    <ArrowUpIcon aria-hidden="true" />
                  </RowIconButton>
                  <RowIconButton
                    label={`Move ${titleOf(id)} down`}
                    disabled={i === chosen.length - 1}
                    onClick={() => move(id, 1)}
                  >
                    <ArrowDownIcon aria-hidden="true" />
                  </RowIconButton>
                </li>
              ))}
            </ol>
          </section>
        ) : null}
        {extra !== undefined && extras.length > 0 ? (
          <fieldset className="flex flex-col">
            <SectionLabel asChild>
              <legend className="mb-section-gap">{extra.title}</legend>
            </SectionLabel>
            {extras.map((x) => check(x.id, x.title))}
          </fieldset>
        ) : null}
        {fieldGroups(shown).map(([group, defs]) => (
          <fieldset key={group} className="flex flex-col">
            <SectionLabel asChild>
              <legend className="mb-section-gap">{group}</legend>
            </SectionLabel>
            {defs.map((f) => check(f.id, f.title, noteOf(f)))}
          </fieldset>
        ))}
        {shown.length === 0 && extras.length === 0 ? (
          <p className="text-body text-muted-foreground">No field has that name.</p>
        ) : null}
      </div>
    </Dialog>
  );
}
