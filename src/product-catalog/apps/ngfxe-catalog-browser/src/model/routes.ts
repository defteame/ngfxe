// SPDX-License-Identifier: MPL-2.0
// The page's routes: what an address shows (`parseRoute`) and every page's address (`href`), the one place one is
// written. A list's state is its query (`./url.ts`); a bare list address opens the person's opening view
// (`./views.ts`) without a redirect. `PAGE_ROOTS` are the first segments the server answers with the page.

import { COMPARE_MAX } from "./compare.ts";
import { type ListState, emptyState } from "./list.ts";
import { type ProductTab, tabOf } from "./tabs.ts";
import { readState, stateQuery } from "./url.ts";
import { defaultOpening, listHref } from "./views.ts";

export type ListName = "products" | "hardware";

/** The inventory's parts (`/hardware?part=`); the items' list is the default. */
export const HARDWARE_PARTS = ["items", "kinds", "families"] as const;
export type HardwarePart = (typeof HARDWARE_PARTS)[number];

/** The comparison's parts (`/compare?part=`); the specification is the default. */
export const COMPARE_PARTS = ["spec", "hardware", "cells"] as const;
export type ComparePart = (typeof COMPARE_PARTS)[number];

/** The product type open in the side panel, and its tab. */
export interface PanelState {
  open: string | null;
  tab: ProductTab;
}

export type Route =
  | { page: "overview" }
  | { page: "products"; list: ListState; opens: boolean }
  | { page: "product"; id: string; tab: ProductTab; anchor: string | null }
  | { page: "family"; id: string }
  | { page: "hardware"; part: HardwarePart; list: ListState; opens: boolean }
  | ({ page: "item"; id: string } & PanelState)
  | ({ page: "compare"; ids: string[] | null; part: ComparePart } & PanelState)
  | { page: "problems" }
  | { page: "sources"; anchor: string | null }
  | { page: "missing" };

/** The paths' first segments that are the page's (`""` is the overview's `/`). */
export const PAGE_ROOTS: readonly string[] = ["", "products", "hardware", "compare", "problems", "sources"];

/** The opening view each list's bare address shows: the person's choice (a query, `""` for the table), else null. */
export type Openings = Partial<Record<ListName, string | null>>;

/** An address's parts as the browser gives them. */
export interface At {
  path: string;
  /** The query, with or without its `?`. */
  search: string;
  /** The fragment, with or without its `#`. */
  hash: string;
}

const one = <T extends string>(all: readonly T[], text: string | null | undefined, fallback: T): T =>
  all.find((x) => x === text) ?? fallback;

function decoded(part: string): string {
  try {
    return decodeURIComponent(part);
  } catch {
    return part;
  }
}

/** A list's state and whether its bare address opens another view: the query's, else the opening view's. */
function listOf(name: ListName, params: URLSearchParams, opening: Openings): { list: ListState; opens: boolean } {
  const opens = defaultOpening(name, opening[name] ?? null);
  const bare = [...params.keys()].length === 0;
  return { list: readState(bare && opens !== null ? new URLSearchParams(opens) : params), opens: opens !== null };
}

/** The compare's names in its address (`ids=A,B`), each once, at most `COMPARE_MAX`; null without `ids`. */
function idsOf(params: URLSearchParams): string[] | null {
  const raw = params.get("ids");
  if (raw === null) return null;
  return [...new Set(raw.split(",").filter((id) => id !== ""))].slice(0, COMPARE_MAX);
}

function panelOf(params: URLSearchParams): PanelState {
  const open = params.get("open");
  return { open: open === null || open === "" ? null : open, tab: tabOf(params.get("tab")) };
}

/** What an address shows (module head). */
export function parseRoute(at: At, opening: Openings = {}): Route {
  const parts = at.path
    .split("/")
    .filter((p) => p !== "")
    .map(decoded);
  const params = new URLSearchParams(at.search.replace(/^\?/, ""));
  const anchor = decoded(at.hash.replace(/^#/, "")) || null;
  const [top, id, more, ...rest] = parts;
  if (rest.length > 0) return { page: "missing" };
  if (top === undefined) return { page: "overview" };
  if (top === "products") {
    if (id === undefined) return { page: "products", ...listOf("products", params, opening) };
    if (more === undefined) return { page: "product", id, tab: tabOf(params.get("tab")), anchor };
    if (more === "family") return { page: "family", id };
    return { page: "missing" };
  }
  if (more !== undefined) return { page: "missing" };
  if (top === "hardware") {
    if (id !== undefined) return { page: "item", id, ...panelOf(params) };
    const part = one(HARDWARE_PARTS, params.get("part"), "items");
    if (part !== "items") return { page: "hardware", part, list: emptyState(), opens: false };
    return { page: "hardware", part, ...listOf("hardware", params, opening) };
  }
  if (id !== undefined) return { page: "missing" };
  if (top === "compare")
    return {
      page: "compare",
      ids: idsOf(params),
      part: one(COMPARE_PARTS, params.get("part"), "spec"),
      ...panelOf(params),
    };
  if (top === "problems") return { page: "problems" };
  if (top === "sources") return { page: "sources", anchor };
  return { page: "missing" };
}

const enc = encodeURIComponent;

/** A query from its parameters, empty ones left out: `?a=1&b=2`, or nothing. */
function query(pairs: readonly (readonly [string, string | null])[]): string {
  const kept = pairs.filter((p): p is [string, string] => p[1] !== null && p[1] !== "");
  return kept.length === 0 ? "" : `?${kept.map(([k, v]) => `${k}=${v}`).join("&")}`;
}

const panelPairs = (panel: Partial<PanelState>) =>
  [
    ["open", panel.open == null ? null : enc(panel.open)],
    ["tab", panel.tab === undefined || panel.tab === "facts" ? null : panel.tab],
  ] as const;

/** The likeness columns: every product type ranked by the inventory it shares with one. */
const LIKENESS_COLS = "designator,model,similarity,shared,main_asic,pmic,hw.rf,year,builds";

/** Every page's address (module head). A list's takes its state (any part of it) and whether its bare address opens
 *  another view (`opens`: an empty state then writes the table's query). */
export const href = {
  overview: (): string => "/",
  /** A list's address for a state's query (`model/url.ts`). */
  listQuery: (list: ListName, query: string, opens = false): string =>
    listHref(list === "products" ? "/products" : "/hardware", query, opens),
  products: (list: Partial<ListState> = {}, opens = false): string =>
    href.listQuery("products", stateQuery({ ...emptyState(), ...list }), opens),
  product: (id: string, tab: ProductTab = "facts", anchor: string | null = null): string =>
    `/products/${enc(id)}${query([["tab", tab === "facts" ? null : tab]])}${anchor === null ? "" : `#${enc(anchor)}`}`,
  family: (id: string): string => `/products/${enc(id)}/family`,
  hardware: (part: HardwarePart = "items", list: Partial<ListState> = {}, opens = false): string =>
    part === "items"
      ? href.listQuery("hardware", stateQuery({ ...emptyState(), ...list }), opens)
      : `/hardware${query([["part", part]])}`,
  item: (id: string, panel: Partial<PanelState> = {}): string => `/hardware/${enc(id)}${query(panelPairs(panel))}`,
  /** The comparison of `ids`, or of the compare set (null). */
  compare: (
    ids: readonly string[] | null = null,
    part: ComparePart = "spec",
    panel: Partial<PanelState> = {},
  ): string =>
    `/compare${query([
      ["ids", ids === null || ids.length === 0 ? null : ids.map(enc).join(",")],
      ["part", part === "spec" ? null : part],
      ...panelPairs(panel),
    ])}`,
  /** The product types ranked by their likeness to `id`. */
  likeness: (id: string): string =>
    href.products({ ref: id, sort: [{ field: "similarity", desc: true }], cols: LIKENESS_COLS.split(",") }),
  /** A list filtered by one facet value, with any other state from `more`. */
  facet: (list: ListName, field: string, value: string, more: Partial<ListState> = {}): string => {
    const state = { ...more, facets: { ...more.facets, [field]: { include: [value], exclude: [] } } };
    return list === "products" ? href.products(state) : href.hardware("items", state);
  },
  problems: (): string => "/problems",
  sources: (anchor: string | null = null): string => `/sources${anchor === null ? "" : `#${enc(anchor)}`}`,
  /** A picture's display copy by its file (`<generation>/<folder>/<name>.webp`) and version: while its version holds,
   *  the browser may keep it. */
  picture: (file: string, v: string): string => `/photo/${file}?v=${enc(v)}`,
  /** A picture's original, held outside the repository (`<name>-original.<ext>`); served only with `--originals`. */
  original: (folder: string, name: string): string => `/original/${folder}/${name}`,
  /** A file of the catalog as text, by its path from the catalog's root. */
  file: (path: string): string => `/file/${path}`,
};
