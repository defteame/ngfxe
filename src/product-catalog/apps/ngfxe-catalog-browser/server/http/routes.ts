// SPDX-License-Identifier: MPL-2.0
// The server's own routes, a table of [pattern, handler]. A pattern's `*` is one segment, its params in order; `**`
// is the rest of the path. Every JSON answer names its reading in `Catalog-Reading`.
//
//   GET /api/status                      the current reading's id, time and counts
//   GET /api/catalog                     the index: rows, inventory, problems
//   GET /api/products/<designator>       a product type's facts.yaml and builds.yaml
//   GET /api/cells/<section>.<key>       one fact cell of every product type
//   GET /api/text                        every statement and note, lower-cased (the deep search)
//   GET /api/search?w=<within>~<words>&in=<parts>   the sentences that hold the words
//   GET /api/hardware/<item>/carriers    the product types that carry an item
//   GET /api/events                      server-sent events: `hello` and `reload`, each with the reading's id
//   GET /photo/<generation>/<folder>/<name>.webp   a display copy its record names, from the pictures' folder
//   GET /original/<generation>/<folder>/<name>-original.<ext>   a held original (`--originals`) that matches its
//                                        record's size and SHA-256
//   GET /file/<path>                     a YAML or Markdown file of the catalog, as plain text

import type { IncomingMessage, ServerResponse } from "node:http";

import {
  DEFAULT_PARTS,
  type Needle,
  SEARCH_PARTS,
  type SearchPart,
  type SearchResult,
  readNeedle,
} from "../../src/model/search.ts";
import type {
  Carrier,
  CatalogIndex,
  CellColumn,
  DeepText,
  ProductDetail,
  Reload,
  Status,
} from "../../src/model/wire.ts";
import type { Catalog } from "../catalog/catalog.ts";
import { type Bodies, problem, send } from "./bodies.ts";
import type { Events } from "./events.ts";
import { original, photo, text } from "./files.ts";

/** What a handler is given. */
export interface Context {
  req: IncomingMessage;
  res: ServerResponse;
  /** The address's path, and the path with its query. */
  path: string;
  address: string;
  query: URLSearchParams;
  catalog: Catalog;
  bodies: Bodies;
  events: Events;
  /** Held originals whose SHA-256 matched their record, by path, with the size and time at that check. */
  verified: Map<string, string>;
}

type Handler = (c: Context, params: readonly string[]) => void | Promise<void>;

/** The current reading's state. */
function statusOf(catalog: Catalog): Status {
  const { index } = catalog.current;
  return {
    reading: index.reading,
    loaded_at: index.loaded_at,
    load_ms: index.load_ms,
    root: index.root,
    products: index.products.length,
    items: index.items.length,
    problems: index.problems.length,
  };
}

/** Sends a JSON body of the current reading, made once a reading. */
const json = (c: Context, make: () => unknown, search = false): Promise<void> =>
  c.bodies.json(c.req, c.res, c.catalog.current.index.reading, search ? c.address : c.path, make, search);

const ROUTES: readonly [pattern: string, handler: Handler][] = [
  ["api/status", (c) => send(c.res, 200, "application/json", JSON.stringify(statusOf(c.catalog) satisfies Status))],
  ["api/catalog", (c) => json(c, () => c.catalog.current.index satisfies CatalogIndex)],
  ["api/text", (c) => json(c, () => c.catalog.deepText() satisfies DeepText)],
  [
    "api/search",
    (c) =>
      json(
        c,
        () => {
          // at most a dozen needles; by default the prose and the specification are searched
          const needles = c.query
            .getAll("w")
            .map(readNeedle)
            .filter((n): n is Needle => n !== null)
            .slice(0, 12);
          const asked = (c.query.get("in") ?? "")
            .split(",")
            .filter((p): p is SearchPart => (SEARCH_PARTS as readonly string[]).includes(p));
          return c.catalog.search(needles, asked.length === 0 ? DEFAULT_PARTS : asked) satisfies SearchResult;
        },
        true,
      ),
  ],
  [
    "api/products/*",
    async (c, [id = ""]) => {
      if (c.catalog.has(id)) await json(c, () => c.catalog.product(id) satisfies ProductDetail | null);
      else problem(c.res, 404, `no product type \`${id}\``);
    },
  ],
  [
    "api/cells/*",
    async (c, [cell = ""]) => {
      const column = c.catalog.cells(cell);
      if (column !== null) await json(c, () => column satisfies CellColumn);
      else problem(c.res, 404, `no fact cell \`${cell}\``);
    },
  ],
  [
    "api/hardware/*/carriers",
    async (c, [item = ""]) => {
      if (c.catalog.current.index.inventory.items.some((i) => i.id === item))
        await json(c, () => c.catalog.carriers(item) satisfies Carrier[]);
      else problem(c.res, 404, `no inventory item \`${item}\``);
    },
  ],
  ["api/events", (c) => c.events.open(c.req, c.res, { reading: c.catalog.current.index.reading } satisfies Reload)],
  ["photo/*/*/*", (c, parts) => photo(c.req, c.res, c.catalog, parts, c.query.get("v"))],
  ["original/*/*/*", (c, parts) => original(c.req, c.res, c.catalog, parts, c.verified)],
  ["file/**", (c, parts) => text(c.req, c.res, c.catalog, parts)],
];

/** A folder or file name as the catalog writes them. It is never `..`, so no route leaves the catalog's folder, and
 *  never ends in a dot, which Windows drops (`dct4.` is `dct4`). */
const SEGMENT = /^[A-Za-z0-9](?:[A-Za-z0-9._-]*[A-Za-z0-9_-])?$/;

/** Whether a path segment may name a catalog's folder or file. */
export const isSegment = (name: string): boolean => SEGMENT.test(name);

/** The handler for a path's segments and its params, or null where no route matches. */
export function route(parts: readonly string[]): [Handler, string[]] | null {
  for (const [pattern, handler] of ROUTES) {
    const want = pattern.split("/");
    const params: string[] = [];
    let ok = true;
    for (const [i, w] of want.entries()) {
      if (w === "**") {
        params.push(...parts.slice(i));
        ok = parts.length > i;
        break;
      }
      const part = parts[i];
      if (part === undefined || (w !== "*" && w !== part)) ok = false;
      else if (w === "*") params.push(part);
      if (!ok) break;
      if (i === want.length - 1 && parts.length !== want.length) ok = false;
    }
    if (ok) return [handler, params];
  }
  return null;
}
