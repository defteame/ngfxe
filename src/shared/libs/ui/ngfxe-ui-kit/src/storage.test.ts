// SPDX-License-Identifier: MPL-2.0
// The page's storage: values kept and read back, JSON included; a refusing storage reads nothing and throws nothing.

import { afterEach, describe, expect, it, vi } from "vitest";

import { clearStorage, getJson, pageStorage, setJson, storageOf } from "./storage";

afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

describe("the page's storage", () => {
  it("keeps, reads and removes a value", () => {
    pageStorage.set("k", "v");
    expect(pageStorage.get("k")).toBe("v");
    pageStorage.remove("k");
    expect(pageStorage.get("k")).toBeNull();
  });

  it("keeps JSON and reads it back; text that does not parse reads as none", () => {
    setJson("j", { a: [1, 2] });
    expect(getJson("j")).toEqual({ a: [1, 2] });
    pageStorage.set("j", "{not json");
    expect(getJson("j")).toBeNull();
    expect(getJson("missing")).toBeNull();
  });

  it("reads nothing and throws nothing where the browser refuses it", () => {
    const refused = () => {
      throw new DOMException("refused", "SecurityError");
    };
    vi.stubGlobal("localStorage", { getItem: refused, setItem: refused, removeItem: refused });
    expect(() => {
      pageStorage.set("k", "v");
      pageStorage.remove("k");
      setJson("j", 1);
    }).not.toThrow();
    expect(pageStorage.get("k")).toBeNull();
    expect(getJson("j")).toBeNull();
  });

  it("guards a given storage, a getter that throws included", () => {
    const kept = new Map<string, string>();
    const store = {
      getItem: (k: string) => kept.get(k) ?? null,
      setItem: (k: string, v: string) => {
        kept.set(k, v);
      },
      removeItem: (k: string) => {
        kept.delete(k);
      },
    };
    const given = storageOf(() => store as unknown as Storage);
    given.set("k", "v");
    expect(kept.get("k")).toBe("v");
    expect(given.get("k")).toBe("v");
    given.remove("k");
    expect(given.get("k")).toBeNull();
    const refused = storageOf(() => {
      throw new DOMException("refused", "SecurityError");
    });
    expect(() => {
      refused.set("k", "v");
      refused.remove("k");
    }).not.toThrow();
    expect(refused.get("k")).toBeNull();
  });

  it("reads nothing where the page has no storage at all", () => {
    vi.stubGlobal("localStorage", undefined);
    expect(pageStorage.get("k")).toBeNull();
    expect(() => {
      pageStorage.set("k", "v");
    }).not.toThrow();
  });

  it("forgets every value the page keeps, and its session's where asked", () => {
    pageStorage.set("a", "1");
    sessionStorage.setItem("b", "2");
    clearStorage();
    expect(pageStorage.get("a")).toBeNull();
    expect(sessionStorage.getItem("b")).toBe("2");
    clearStorage("session");
    expect(sessionStorage.getItem("b")).toBeNull();
    vi.stubGlobal("localStorage", undefined);
    expect(() => {
      clearStorage();
    }).not.toThrow();
  });
});
