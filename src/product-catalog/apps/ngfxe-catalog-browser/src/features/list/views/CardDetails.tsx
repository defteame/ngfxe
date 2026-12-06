// SPDX-License-Identifier: MPL-2.0
// What a gallery or timeline card says by its picture, as the toolbar's Details choose: a line a field or a few
// ("DCT-4 · UPP · S40 2nd"), each cut at the card's edge. Every card of a view has the same lines, so all are equally
// tall; a line with nothing to say stays, empty.

import type { ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

import { type Details, cardLines } from "../../../model/details.ts";
import { int } from "../../../model/facts.ts";
import type { Catalogue, FieldDef } from "../../../model/fields.ts";
import { membersOf, typesWords } from "../../../model/fold.ts";
import { valueText } from "../../../model/list.ts";
import { type CellColumn, type Row, cellOf, nameOf } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import { DateWords, dateWords, statementsText } from "../../parts/index.ts";

/** Fields a line shows as their value alone; the others lead with their name (a stacked table row's facts too). */
export const BARE = new Set([
  "model",
  "designator",
  "date",
  "firmware",
  "generation",
  "family",
  "ui",
  "main_asic",
  "pmic",
  "dsp",
  "radio",
  "bands",
  "names",
  "form_factor",
  "line",
]);

interface Part {
  field: string;
  node: ReactNode;
  /** The part with its field's name, for the line's tooltip. */
  title: string;
}

function partOf(
  field: string,
  def: FieldDef | undefined,
  row: Row,
  cells: ReadonlyMap<string, CellColumn>,
): Part | null {
  const title = def?.title ?? field;
  if (field === "date") {
    const words = dateWords(row);
    return words === ""
      ? null
      : { field, node: <DateWords row={row} className="tabular-nums" />, title: `Date: ${words}` };
  }
  if (field === "firmware") {
    const read = cellOf(row, "firmware") === true;
    const builds = int(cellOf(row, "builds"));
    const words = !read ? "no firmware read" : builds === null ? "firmware read" : count(builds, "build");
    return { field, node: words, title: `Firmware: ${words}` };
  }
  if (def === undefined) return null;
  // a folded model's card lists its types: `RM-409 · 417`
  const members = membersOf(row);
  if (field === "designator" && members.length > 1) {
    return { field, node: typesWords(members), title: `Product types: ${members.join(", ")}` };
  }
  let text: string;
  if (def.lazy === true) {
    const statements = cells.get(field)?.[row.id];
    text = statements === undefined ? "" : statementsText(statements);
  } else if (field === "model") {
    text = nameOf(row);
  } else {
    text = valueText(def, cellOf(row, field));
    if (text !== "" && def.unit !== undefined)
      text = `${field === "size_mm" ? text.replace(/ x /g, " × ") : text} ${def.unit}`;
  }
  if (text === "") return null;
  const bare = BARE.has(field) || def.lazy === true || def.unit !== undefined;
  return { field, node: bare ? text : `${title}: ${text}`, title: `${title}: ${text}` };
}

export function CardDetails({
  row,
  details,
  catalogue,
  cells,
  dense,
}: {
  row: Row;
  details: Details;
  catalogue: Catalogue;
  cells: ReadonlyMap<string, CellColumn>;
  /** The timeline's: every line a note's size. */
  dense: boolean;
}): ReactNode {
  const lines = cardLines(details.fields);
  if (lines.length === 0) return null;
  return (
    <span className={cn("flex min-w-0 flex-1 flex-col", dense ? "py-1" : "px-3 py-2")} data-card-words="">
      {lines.map((line) => {
        const parts = line.map((f) => partOf(f, catalogue.get(f), row, cells)).filter((p): p is Part => p !== null);
        const head = line[0];
        const title = head === "model";
        return (
          <span
            key={line.join("+")}
            data-line={line.join("+")}
            title={parts.map((p) => p.title).join(" · ") || undefined}
            className={cn(
              "block min-w-0 truncate",
              title && !dense ? "text-card-title font-strong" : "text-note",
              title && dense && "font-strong",
              title || head === "date" ? "text-foreground" : "text-muted-foreground",
              head === "designator" && "font-mono",
            )}
          >
            {parts.length === 0
              ? " "
              : parts.map((p, j) => (
                  <span key={p.field}>
                    {j > 0 ? <span aria-hidden="true"> · </span> : null}
                    {p.node}
                  </span>
                ))}
          </span>
        );
      })}
    </span>
  );
}
