// SPDX-License-Identifier: MPL-2.0
// The server's API answered from a test catalog's reading, with no server: what a page test's store reads. A test may
// make keys fail, count what was asked, and send the event stream's events.

import type { Catalog } from "../../test/support.ts";
import { type Key, urlOf } from "../model/keys.ts";
import { DEFAULT_PARTS, type SearchPart, readNeedle } from "../model/search.ts";
import type { Api, Got, StreamEvent } from "../store/api.ts";

export interface FakeApi extends Api {
  /** Every key asked, in order. */
  asked: Key[];
  /** Keys answered with a failure while they are here. */
  failing: Set<Key>;
  /** Sends the stream's followers an event. */
  emit: (e: StreamEvent) => void;
}

/** The value the server gives for `key` over `catalog`, or null for none (a 404). */
function answer(catalog: Catalog, key: Key): unknown {
  const { pathname, searchParams } = new URL(urlOf(key), "http://localhost");
  const [, , what, id, more] = pathname.split("/").map(decodeURIComponent);
  if (what === "search") {
    const needles = searchParams
      .getAll("w")
      .map(readNeedle)
      .filter((n) => n !== null);
    const parts = (searchParams.get("in") ?? "").split(",").filter((x): x is SearchPart => x !== "");
    return catalog.search(needles, parts.length === 0 ? DEFAULT_PARTS : parts);
  }
  if (what === "products" && id !== undefined) return catalog.has(id) ? catalog.product(id) : null;
  if (what === "cells" && id !== undefined) return catalog.cells(id);
  if (what === "text") return catalog.deepText();
  if (what === "hardware" && id !== undefined && more === "carriers") return catalog.carriers(id);
  return null;
}

export function fakeApi(catalog: Catalog): FakeApi {
  const followers = new Set<(e: StreamEvent) => void>();
  const asked: Key[] = [];
  const failing = new Set<Key>();
  const reading = () => catalog.current.index.reading;
  return {
    asked,
    failing,
    index: () => Promise.resolve({ reading: reading(), value: catalog.current.index }),
    get: (key: Key) => {
      asked.push(key);
      if (failing.has(key)) return Promise.reject(new Error("the server answered 500"));
      const value = answer(catalog, key);
      return value === null
        ? Promise.reject(new Error(`no such address: ${urlOf(key)}`))
        : Promise.resolve({ reading: reading(), value } as Got<never>);
    },
    events: (on) => {
      followers.add(on);
      return () => followers.delete(on);
    },
    emit: (e) => {
      for (const on of followers) on(e);
    },
  };
}
