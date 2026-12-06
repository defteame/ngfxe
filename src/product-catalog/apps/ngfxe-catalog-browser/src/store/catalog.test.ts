// SPDX-License-Identifier: MPL-2.0
// Tests the catalog's store over a fake server: a failed key and its retry, a new reading published whole, answers of
// another reading, refreshes superseded, the searches kept, the stream's events and the preset.
import { describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { type Key, cellsKey, productKey, searchKey } from "../model/keys.ts";
import type { CatalogIndex } from "../model/wire.ts";
import type { Api, StreamEvent } from "./api.ts";
import { SEARCHES_KEPT, createCatalog } from "./catalog.ts";

const fixture = (await catalogOf(FIXTURE)).current.index;

/** The fixture's index as reading `id` (`<start>-<n>`). */
const indexAt = (id: string): CatalogIndex => ({ ...fixture, reading: id });

/** A server whose reading and answers a test sets; held, it answers only when released. */
function server(reading: string) {
  let now = reading;
  const values = new Map<Key, unknown>();
  const failing = new Set<Key>();
  let held: (() => void)[] | null = null;
  const asked: (Key | "index")[] = [];
  let follower: ((e: StreamEvent) => void) | null = null;
  const later = <T>(make: () => T): Promise<T> =>
    new Promise((resolve, reject) => {
      const answer = () => {
        try {
          resolve(make());
        } catch (e) {
          reject(e instanceof Error ? e : new Error(String(e)));
        }
      };
      if (held === null) queueMicrotask(answer);
      else held.push(answer);
    });
  const api: Api = {
    // each answer is of the reading when it was asked
    index: () => {
      asked.push("index");
      const at = now;
      return later(() => ({ reading: at, value: indexAt(at) }));
    },
    get: (key) => {
      asked.push(key);
      const at = now;
      const value = values.get(key) ?? {};
      return later(() => {
        if (failing.has(key)) throw new Error("the server answered 500");
        return { reading: at, value: value as never };
      });
    },
    events: (on) => {
      follower = on;
      return () => {
        follower = null;
      };
    },
  };
  return {
    api,
    values,
    failing,
    asked,
    indexes: () => asked.filter((a) => a === "index").length,
    move: (id: string) => {
      now = id;
    },
    hold: () => {
      held = [];
    },
    /** Answers what waits, oldest first, or the `nth` alone. */
    release: (nth?: number) => {
      const waiting = held ?? [];
      if (nth === undefined) {
        held = null;
        for (const answer of waiting) answer();
      } else waiting.splice(nth, 1)[0]?.();
    },
    emit: (e: StreamEvent) => follower?.(e),
  };
}

/** Lets every answered promise run on. */
const settle = async () => {
  for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
};

describe("the catalog's store", () => {
  it("is ready at once on a preset index, and reads no index", () => {
    const s = server("a-1");
    const store = createCatalog(s.api, { index: indexAt("a-1") });
    expect(store.getState().phase).toBe("ready");
    expect(store.getState().reading?.id).toBe("a-1");
    store.getState().start();
    expect(s.indexes()).toBe(0);
  });

  it("starts by reading the index, and says why when it cannot", async () => {
    const s = server("a-1");
    s.hold();
    const store = createCatalog(s.api);
    store.getState().start();
    expect(store.getState().phase).toBe("starting");
    s.release();
    await settle();
    expect(store.getState().phase).toBe("ready");
    const down = createCatalog({ ...s.api, index: () => Promise.reject(new Error("Failed to fetch")) });
    down.getState().start();
    await settle();
    expect(down.getState()).toMatchObject({ phase: "failed", startError: "Failed to fetch", reading: null });
  });

  it("starts again on a refresh after a failed start, and says why the new one failed", async () => {
    const s = server("a-1");
    let why: string | null = "Failed to fetch";
    const store = createCatalog({
      ...s.api,
      index: () => (why === null ? s.api.index() : Promise.reject(new Error(why))),
    });
    store.getState().start();
    await settle();
    expect(store.getState()).toMatchObject({ phase: "failed", startError: "Failed to fetch" });
    why = "the server answered 503";
    const again = store.getState().refresh();
    expect(store.getState()).toMatchObject({ phase: "starting", startError: null });
    await again;
    expect(store.getState()).toMatchObject({ phase: "failed", startError: "the server answered 503" });
    why = null;
    await store.getState().refresh();
    expect(store.getState()).toMatchObject({ phase: "ready", startError: null });
  });

  it("keeps a failed key's error until it is retried", async () => {
    const s = server("a-1");
    const store = createCatalog(s.api, { index: indexAt("a-1") });
    const key = productKey("ZA-1");
    s.failing.add(key);
    store.getState().want(key);
    await settle();
    expect(store.getState().entries.get(key)).toEqual({ status: "error", error: "the server answered 500" });
    // wanted again, it is not read again on its own
    store.getState().want(key);
    await settle();
    expect(s.asked.filter((a) => a === key)).toHaveLength(1);
    s.failing.delete(key);
    s.values.set(key, { id: "ZA-1" });
    store.getState().retry(key);
    expect(store.getState().entries.get(key)).toEqual({ status: "loading" });
    await settle();
    expect(store.getState().entries.get(key)).toEqual({ status: "ready", value: { id: "ZA-1" } });
  });

  it("publishes a new reading with its wanted keys in one change: never two readings mixed", async () => {
    const s = server("a-1");
    const key = cellsKey("parts.display");
    s.values.set(key, { at: "a-1" });
    const store = createCatalog(s.api, { index: indexAt("a-1") });
    store.getState().want(key);
    await settle();
    const seen: string[] = [];
    store.subscribe((state) => {
      const entry = state.entries.get(key);
      seen.push(
        `${state.reading?.id} ${entry?.status === "ready" ? (entry.value as { at: string }).at : entry?.status}`,
      );
    });
    s.move("a-2");
    s.values.set(key, { at: "a-2" });
    s.hold();
    const done = store.getState().refresh();
    // the index has come; the cells have not: the old reading stays shown
    s.release(0);
    await settle();
    expect(store.getState().reading?.id).toBe("a-1");
    expect(store.getState().refreshing).toBe(true);
    s.release();
    await done;
    expect(store.getState().reading?.id).toBe("a-2");
    expect(store.getState().entries.get(key)).toEqual({ status: "ready", value: { at: "a-2" } });
    expect(seen.every((line) => line === "a-1 a-1" || line === "a-2 a-2")).toBe(true);
    expect(seen.at(-1)).toBe("a-2 a-2");
  });

  it("drops an answer of an older reading, and reads a newer one once, however many answers name it", async () => {
    const s = server("a-1");
    const store = createCatalog(s.api, { index: indexAt("a-1") });
    const [one, two, three] = [productKey("ZA-1"), productKey("ZA-2"), productKey("ZA-3")];
    s.move("a-0");
    store.getState().want(one);
    await settle();
    expect(store.getState().entries.get(one)).toEqual({ status: "loading" });
    expect(s.indexes()).toBe(0);
    s.move("a-2");
    store.getState().want(two);
    store.getState().want(three);
    await settle();
    expect(s.indexes()).toBe(1);
    expect(store.getState().reading?.id).toBe("a-2");
    // every wanted key read under the new reading, the dropped one with them
    for (const key of [one, two, three]) expect(store.getState().entries.get(key)?.status).toBe("ready");
  });

  it("lets a refresh started during another supersede it", async () => {
    const s = server("a-1");
    const store = createCatalog(s.api, { index: indexAt("a-1") });
    s.hold();
    s.move("a-2");
    const first = store.getState().refresh();
    s.move("a-3");
    const second = store.getState().refresh();
    // the second's index answers first; the first's, later, is dropped
    s.release(1);
    await second;
    s.release();
    await first;
    expect(store.getState().reading?.id).toBe("a-3");
    expect(store.getState().refreshing).toBe(false);
  });

  it("keeps at most 32 searches, the wanted ones whatever their age", async () => {
    const s = server("a-1");
    const store = createCatalog(s.api, { index: indexAt("a-1") });
    const search = (i: number) => searchKey([{ text: `word${i}`, within: null }], ["account"]);
    store.getState().want(search(0));
    store.getState().want(search(1));
    for (let i = 2; i < 102; i++) {
      store.getState().want(search(i));
      store.getState().release(search(i));
    }
    await settle();
    const kept = [...store.getState().entries.keys()].filter((k) => k.startsWith("search/"));
    expect(kept.length).toBeLessThanOrEqual(SEARCHES_KEPT);
    expect(kept).toContain(search(0));
    expect(kept).toContain(search(1));
    expect(kept).toContain(search(101));
  });

  it("refreshes on a hello of another reading, not of the one shown, and on a reload", async () => {
    const s = server("a-1");
    const store = createCatalog(s.api, { index: indexAt("a-1") });
    store.getState().start();
    s.emit({ kind: "hello", reading: "a-1" });
    await settle();
    expect(s.indexes()).toBe(0);
    expect(store.getState().live).toBe("live");
    s.move("b-1");
    s.emit({ kind: "hello", reading: "b-1" });
    await settle();
    expect(s.indexes()).toBe(1);
    expect(store.getState().reading?.id).toBe("b-1");
    s.move("b-2");
    s.emit({ kind: "reload", reading: "b-2" });
    await settle();
    expect(store.getState().reading?.id).toBe("b-2");
    s.emit({ kind: "down" });
    expect(store.getState().live).toBe("off");
  });

  it("is live only after a hello, and down until the hello of a reopened stream", () => {
    const s = server("a-1");
    const store = createCatalog(s.api, { index: indexAt("a-1") });
    store.getState().start();
    expect(store.getState().live).toBe("connecting");
    s.emit({ kind: "hello", reading: "a-1" });
    expect(store.getState().live).toBe("live");
    s.emit({ kind: "connecting" });
    expect(store.getState().live).toBe("connecting");
    s.emit({ kind: "down" });
    s.emit({ kind: "connecting" });
    expect(store.getState().live).toBe("off");
    s.emit({ kind: "hello", reading: "a-1" });
    expect(store.getState().live).toBe("live");
  });

  it("drops a key no one wants at the next reading", async () => {
    const s = server("a-1");
    const store = createCatalog(s.api, { index: indexAt("a-1") });
    const [kept, left] = [productKey("ZA-1"), productKey("ZA-3")];
    store.getState().want(kept);
    store.getState().want(left);
    await settle();
    store.getState().release(left);
    expect(store.getState().entries.has(left)).toBe(true);
    s.move("a-2");
    await store.getState().refresh();
    expect([...store.getState().entries.keys()]).toEqual([kept]);
  });
});
