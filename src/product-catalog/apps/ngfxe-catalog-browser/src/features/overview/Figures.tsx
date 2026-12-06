// SPDX-License-Identifier: MPL-2.0
// The overview's headline figures, each a card that links to what it counts.

import type { ReactNode } from "react";

import { int, str } from "../../model/facts.ts";
import { href } from "../../model/routes.ts";
import { type ProductRow, cellOf } from "../../model/wire.ts";
import { count } from "../../model/words.ts";
import { useLookups } from "../../store/hooks.ts";
import { StatFigure } from "../../shared/ui/StatFigure.tsx";

export function Figures(): ReactNode {
  const { products, items, index } = useLookups();
  const n = (test: (r: ProductRow) => boolean) => products.filter(test).length;
  const builds = products.reduce((sum, r) => sum + (int(cellOf(r, "builds")) ?? 0), 0);
  const dated = n((r) => str(cellOf(r, "released")) !== null || str(cellOf(r, "announced")) !== null);
  const errors = index.problems.filter((p) => p.level === "error").length;
  return (
    <div className="grid grid-cols-2 gap-3 @2xl/page:grid-cols-4 @6xl/page:grid-cols-7">
      <StatFigure
        label="Product types"
        value={products.length}
        href={href.products()}
        note={`${count(index.files.facts, "facts.yaml file")} read`}
      />
      <StatFigure
        label="Phones"
        value={n((r) => cellOf(r, "category") === "phone")}
        href={href.facet("products", "category", "phone")}
        note={count(
          n((r) => cellOf(r, "category") !== "phone"),
          "car phone or terminal",
          "car phones and terminals",
        )}
      />
      <StatFigure
        label="With firmware read"
        value={n((r) => cellOf(r, "firmware") === true)}
        href={href.facet("products", "firmware", "yes")}
        note={`${count(builds, "build")} in all`}
      />
      <StatFigure
        label="With a photo"
        value={n((r) => cellOf(r, "photo") !== "none")}
        href={href.products({ q: "has:photo", view: "gallery" })}
        note={`${n((r) => cellOf(r, "photo") === "own")} their own, ${n((r) => cellOf(r, "photo") === "shared")} a relative's`}
      />
      <StatFigure
        label="With a date"
        value={dated}
        href={href.products({ q: "has:date", view: "timeline" })}
        note={dated === 0 ? "None recorded yet" : "Announced or released"}
      />
      <StatFigure
        label="Inventory items"
        value={items.length}
        href={href.hardware()}
        note={count(index.inventory.kinds.length, "kind")}
      />
      <StatFigure
        label="Problems"
        value={index.problems.length}
        href={href.problems()}
        note={
          index.problems.length === 0
            ? "Every file read and held to the schema"
            : `${errors.toLocaleString("en")} unreadable, ${count(index.problems.length - errors, "warning")}`
        }
      />
    </div>
  );
}
