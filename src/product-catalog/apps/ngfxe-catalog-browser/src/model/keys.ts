// SPDX-License-Identifier: MPL-2.0
// What the page reads from the server besides the index, each named by a key, and the key's address. The store keeps
// one entry a key (`store/catalog.ts`).

import { type Needle, type SearchPart, type SearchResult, needleParam } from "./search.ts";
import type { Carrier, CellColumn, DeepText, ProductDetail } from "./wire.ts";

export type Key = `product/${string}` | `cells/${string}` | "text" | `carriers/${string}` | `search/${string}`;

/** The value a key's address answers with. */
export type ValueOf<K extends Key> = K extends `product/${string}`
  ? ProductDetail
  : K extends `cells/${string}`
    ? CellColumn
    : K extends "text"
      ? DeepText
      : K extends `carriers/${string}`
        ? Carrier[]
        : SearchResult;

export const productKey = (id: string): `product/${string}` => `product/${id}`;
export const cellsKey = (cell: string): `cells/${string}` => `cells/${cell}`;
export const carriersKey = (item: string): `carriers/${string}` => `carriers/${item}`;
export const TEXT_KEY = "text";

/** A search's key: its needles (each written as its URL parameter, encoded) and its parts. */
export function searchKey(needles: readonly Needle[], parts: readonly SearchPart[]): `search/${string}` {
  return `search/${needles.map((n) => encodeURIComponent(needleParam(n))).join(",")}/${parts.join(",")}`;
}

export const isSearch = (key: Key): key is `search/${string}` => key.startsWith("search/");

/** The server's address for a key. */
export function urlOf(key: Key): string {
  if (key === "text") return "/api/text";
  const cut = key.indexOf("/");
  const kind = key.slice(0, cut);
  const rest = key.slice(cut + 1);
  switch (kind) {
    case "product":
      return `/api/products/${encodeURIComponent(rest)}`;
    case "cells":
      return `/api/cells/${rest}`;
    case "carriers":
      return `/api/hardware/${encodeURIComponent(rest)}/carriers`;
    default: {
      const split = rest.lastIndexOf("/");
      const words = rest.slice(0, split);
      const w =
        words === ""
          ? ""
          : words
              .split(",")
              .map((n) => `&w=${n}`)
              .join("");
      return `/api/search?in=${rest.slice(split + 1)}${w}`;
    }
  }
}

/** Whether reading `a` is newer than `b`. A reading is `<server start, base 36>-<n>`; a later start is newer. */
export function isNewer(a: string, b: string | null): boolean {
  if (b === null) return true;
  const [startA = "", nA = ""] = a.split("-");
  const [startB = "", nB = ""] = b.split("-");
  const sa = Number.parseInt(startA, 36);
  const sb = Number.parseInt(startB, 36);
  if (Number.isNaN(sa) || Number.isNaN(sb)) return a !== b;
  return sa !== sb ? sa > sb : Number(nA) > Number(nB);
}
