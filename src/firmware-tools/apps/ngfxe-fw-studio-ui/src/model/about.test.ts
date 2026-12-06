// SPDX-License-Identifier: MPL-2.0
// About's facts: one list, each said once; the host's paths as literals.

import { describe, expect, it } from "vitest";

import { aboutFacts } from "./about";

describe("About's facts", () => {
  it("name the version, the backend once, where it runs, the engine and its knowledge base", () => {
    const facts = aboutFacts({
      version: "0.3.1",
      backend: "Web · 1 worker",
      engine: { version: "0.3.1", formats: 52, kb: "0123456789abcdef0123" },
      lines: ["Web · the core and the engine in this tab's workers"],
    });
    expect(facts.map((f) => [f.name, f.value])).toEqual([
      ["Version", "0.3.1"],
      ["Backend", "Web · 1 worker"],
      ["Runs", "the core and the engine in this tab's workers"],
      ["Engine", "0.3.1 · 52 formats"],
      ["Knowledge base", "0123456789abcdef"],
    ]);
    expect(facts.filter((f) => f.literal).map((f) => f.name)).toEqual(["Knowledge base"]);
  });

  it("keep the desktop's folders as named literals, and wait for the engine", () => {
    const facts = aboutFacts({
      version: "0.3.1",
      backend: "Native · 4 workers",
      engine: null,
      lines: [
        "Native · the system's web view (Tauri) · the core in this process",
        "Settings: C:/ngfxe/settings",
        "Die cache: C:/ngfxe/cache/dies",
      ],
    });
    expect(facts.map((f) => [f.name, f.value, f.literal])).toEqual([
      ["Version", "0.3.1", false],
      ["Backend", "Native · 4 workers", false],
      ["Runs", "the system's web view (Tauri) · the core in this process", false],
      ["Settings", "C:/ngfxe/settings", true],
      ["Die cache", "C:/ngfxe/cache/dies", true],
    ]);
  });
});
