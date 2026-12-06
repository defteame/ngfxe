// SPDX-License-Identifier: MPL-2.0
// The lists over the test catalog at 25 addresses, pinned in `list-cases.json` (`WRITE_CASES=1` writes it again): for
// each, the address it settles at, its view, the rows and groups in order, the count, the open facets' counts and the
// query's issues, all read from the page's data attributes.
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { act } from "@testing-library/react";
import { afterAll, afterEach, describe, expect, it } from "vitest";

import { WRITING, readCases, writeCases } from "../../test/cases.ts";
import { FIXTURE, catalogOf } from "../../test/support.ts";
import { address, forgetKept, renderAt } from "./render.tsx";

const catalog = await catalogOf(FIXTURE);

/** The addresses: facets, nots, ranges, the query language (with a fact cell's column, with the statements), sort,
 *  group, the variants folded and apart, the timeline's lineage, the sentences' parts, and the inventory. */
const URLS = [
  "/products",
  "/products?view=table",
  "/products?view=table&variants=apart",
  "/products?f.family=upp&f.radio=gsm",
  "/products?f.family=upp&x.hw.pmic=pow-e&f.radio=gsm",
  "/products?x.family=rap&x.category=car-phone&f.generation=dct4",
  "/products?f.family=&f.category=phone",
  "/products?r.year=2003..2005",
  "/products?r.year=..2004&r.released=2003-Q2..",
  "/products?q=family:upp has:camera -category:car-phone year>=2003",
  "/products?q=family:upp flavour:blue year>",
  "/products?q=parts.display~130x130&cols=designator,parts.display&variants=apart",
  "/products?q=(family:upp OR family:rap) NOT has:camera",
  "/products?q=torch&deep=1",
  "/products?sort=-year,designator",
  "/products?sort=model&variants=apart",
  "/products?group=generation",
  "/products?group=family,generation&sort=year",
  "/products?view=gallery&sort=designator&group=year&variants=apart",
  "/products?view=timeline&group=family",
  "/products?view=timeline&lineage=0&axis=announced",
  '/products?view=search&q="colour"&in=account,facts',
  "/hardware",
  "/hardware?f.kind=rf&q=has:product_count",
  "/hardware?group=kind&sort=-product_count",
];

interface Case {
  address: string;
  view: string | null;
  count: string | null;
  ids: string[];
  groups: string[];
  /** Each open facet's values in order, with their counts: `value count`. */
  facets: Record<string, string[]>;
  issues: string[];
}

/** What the page shows, from its data attributes. */
function read(): Case {
  const result = document.querySelector<HTMLElement>("[data-view]");
  const facets: Record<string, string[]> = {};
  for (const facet of document.querySelectorAll<HTMLElement>("[data-facet]")) {
    const values = [...facet.querySelectorAll<HTMLElement>("[data-value]")].map(
      (v) => `${v.dataset.value ?? ""} ${v.querySelector<HTMLElement>("[data-count]")?.dataset.count ?? "?"}`,
    );
    if (values.length > 0) facets[facet.dataset.facet ?? ""] = values;
  }
  const status = document.querySelector<HTMLElement>("[data-testid=issues]");
  return {
    address: address(),
    view: result?.dataset.view ?? null,
    count: document.querySelector("[data-testid=count]")?.textContent ?? null,
    ids: [...(result?.querySelectorAll<HTMLElement>("[data-row-id]") ?? [])].map((r) => r.dataset.rowId ?? ""),
    groups: [...(result?.querySelectorAll<HTMLElement>("[data-group]") ?? [])].map(
      (g) => `${g.dataset.group ?? ""} ${g.textContent}`,
    ),
    facets,
    issues: status === null ? [] : (status.getAttribute("title") ?? "").split("\n"),
  };
}

/** The page once its fetches have answered: the same reading three times running. */
async function settled(): Promise<Case> {
  let last = "";
  let same = 0;
  for (let i = 0; i < 200; i++) {
    await act(async () => {
      await new Promise((r) => setTimeout(r, 5));
    });
    const now = JSON.stringify(read());
    same = now === last ? same + 1 : 0;
    last = now;
    if (same === 2) return JSON.parse(now) as Case;
  }
  throw new Error(`the page did not settle: ${last}`);
}

const FILE = join(dirname(fileURLToPath(import.meta.url)), "list-cases.json");
const pinned = readCases(FILE) as Record<string, Case>;
const measured: Record<string, Case> = {};

afterEach(forgetKept);

afterAll(() => {
  writeCases(FILE, measured);
});

describe("the lists at 25 addresses", () => {
  it("has a case for each address, and no other", () => {
    expect(URLS).toHaveLength(25);
    if (!WRITING) expect(Object.keys(pinned)).toEqual(URLS);
  });

  it.each(URLS)("%s", async (url) => {
    renderAt(url, catalog);
    const now = await settled();
    measured[url] = now;
    if (!WRITING) expect(now).toEqual(pinned[url]);
  });
});
