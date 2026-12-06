// SPDX-License-Identifier: MPL-2.0
// What a browser must have for the web core (../src/needs.ts), over browsers made of a table: one with every feature
// lacks none; each feature taken away is named, at its time (to start the core, or to show a running phone), with the
// versions it came in; the WebAssembly probe validates where every feature is (Node's V8 here).

import { describe, expect, it } from "vitest";

import { NEEDS, WASM_PROBE, lacking, lackingWords, type BrowserScope } from "../src/needs.ts";

/** A worker's constructor that reads its options' `type` (module workers), then refuses the address. */
function moduleWorker(_url: string, options: { type?: string }): never {
  throw new Error(`SecurityError: the address refused (a ${options.type ?? "classic"} worker)`);
}

/** A worker's constructor of classic workers alone: `type` never read. */
function classicWorker(_url: string, _options: object): never {
  throw new Error("SecurityError: the address refused");
}

/** A browser with every feature, but those `without` names; `with` replaces some. */
function browser(without: (keyof BrowserScope)[] = [], given: Partial<BrowserScope> = {}): BrowserScope {
  const all: BrowserScope = {
    Worker: moduleWorker,
    WebAssembly: { validate: () => true },
    // any constructor
    OffscreenCanvas: Object,
    HTMLCanvasElement: { prototype: { transferControlToOffscreen: () => null } },
    ...given,
  };
  return Object.fromEntries(Object.entries(all).filter(([k]) => !(without as string[]).includes(k)));
}

const ids = (scope: BrowserScope, at: "start" | "phone") => lacking(scope, at).map((n) => n.id);

describe("a browser's must-haves", () => {
  it("lacks none with every feature, to start or to show a phone", () => {
    expect(ids(browser(), "start")).toEqual([]);
    expect(ids(browser(), "phone")).toEqual([]);
    expect(lackingWords(lacking(browser(), "phone"), "phone")).toBeNull();
  });

  it("names module workers where the worker's constructor never reads its type, or there is none", () => {
    expect(ids(browser([], { Worker: classicWorker }), "start")).toEqual(["module_workers"]);
    expect(ids(browser(["Worker"]), "start")).toEqual(["module_workers"]);
  });

  it("names WebAssembly where the probe does not validate, or there is none", () => {
    expect(ids(browser([], { WebAssembly: { validate: () => false } }), "start")).toEqual(["wasm"]);
    const throws = {
      validate: (): boolean => {
        throw new Error("no");
      },
    };
    expect(ids(browser([], { WebAssembly: throws }), "start")).toEqual(["wasm"]);
    expect(ids(browser(["WebAssembly"]), "start")).toEqual(["wasm"]);
  });

  it("names OffscreenCanvas to show a phone alone, the core starting without it", () => {
    expect(ids(browser(["OffscreenCanvas"]), "start")).toEqual([]);
    expect(ids(browser(["OffscreenCanvas"]), "phone")).toEqual(["offscreen_canvas"]);
    const noTransfer = browser([], { HTMLCanvasElement: { prototype: {} } });
    expect(ids(noTransfer, "phone")).toEqual(["offscreen_canvas"]);
  });

  it("asks of a phone what the core's start asks too", () => {
    expect(ids(browser(["Worker", "OffscreenCanvas"]), "phone")).toEqual(["module_workers", "offscreen_canvas"]);
  });

  it("says the feature and the versions it came in, each of several", () => {
    expect(lackingWords(lacking(browser(["OffscreenCanvas"]), "phone"), "phone")).toBe(
      "This browser cannot run a phone: it has no OffscreenCanvas (a canvas a worker draws on), which came in " +
        "Chrome 69, Edge 79, Firefox 105 and Safari 16.4.",
    );
    expect(lackingWords(lacking(browser(["Worker", "WebAssembly"]), "start"), "start")).toBe(
      "This browser cannot run the emulator: it has no module workers (a worker that loads its code as a module), " +
        "which came in Chrome and Edge 80, Firefox 114 and Safari 15; nor WebAssembly's reference types and bulk " +
        "memory, which came in Chrome and Edge 96, Firefox 79 and Safari 15.1.",
    );
  });

  it("holds each feature once, those of the start before the phone's", () => {
    expect(new Set(NEEDS.map((n) => n.id)).size).toBe(NEEDS.length);
    const at = NEEDS.map((n) => n.at);
    expect(at.indexOf("phone")).toBeGreaterThan(at.lastIndexOf("start"));
  });

  it("validates its WebAssembly probe where every feature is", () => {
    expect(WebAssembly.validate(WASM_PROBE)).toBe(true);
    // and a module it is not: the probe's body cut short
    expect(WebAssembly.validate(WASM_PROBE.slice(0, WASM_PROBE.length - 1))).toBe(false);
  });
});
