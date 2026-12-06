// SPDX-License-Identifier: MPL-2.0
// A pre-built firmware image's row in words: a download as it stands (in this browser's words and this computer's), and
// what an Update does.

import { describe, expect, it } from "vitest";

import type { ImageOfferRow } from "../../core/types";
import type { ReadyEntry } from "./readyMade";
import { registryWords, transferText, updateWords } from "./readyMadeWords";
import { where } from "./words";

const BROWSER = where(false);
const COMPUTER = where(true);
const ROW = { size: 16_777_216, download: 4_000_000 } as ImageOfferRow;

function entry(state: ReadyEntry["state"], over: Partial<ReadyEntry> = {}): ReadyEntry {
  return { id: "r", state, row: ROW, key: null, image: null, fetch: null, over: null, hidden: [], ...over };
}

describe("a registry row's words", () => {
  it("names where a row comes from: its first registry, then any other", () => {
    expect(registryWords(undefined)).toBeNull();
    expect(registryWords([])).toBeNull();
    expect(registryWords([{ name: "ngfxe's registry", host: "files.ngfxe.com" }])).toBe(
      "From ngfxe's registry, files.ngfxe.com",
    );
    expect(
      registryWords([
        { name: "ngfxe's registry", host: "files.ngfxe.com" },
        { name: "My mirror", host: "mirror.example" },
      ]),
    ).toBe("From ngfxe's registry, files.ngfxe.com · also from My mirror");
  });

  it("say a download as it stands", () => {
    expect(transferText({ kind: "running", done: 0, total: 0, resumed: 0 }, BROWSER)).not.toBe("");
    expect(transferText({ kind: "running", done: 1000, total: 2000, resumed: 500 }, BROWSER)).toContain("resumed at");
    expect(transferText({ kind: "done", key: "k" }, COMPUTER)).toBe("on this computer");
    expect(transferText({ kind: "failed", why: "the network" }, BROWSER)).toBe("failed: the network");
    expect(transferText({ kind: "cancelled" }, BROWSER)).toBe("cancelled (a later download resumes it)");
  });

  it("say what an Update does: replacing where it is kept, or beside the older copy", () => {
    expect(updateWords(entry("update", { fetch: { id: "r", replace: true } }))).toBe(
      "Replaces it with the newer one; phone instances that ran keep their memory.",
    );
    expect(updateWords(entry("update", { fetch: { id: "r", replace: false } }))).toBe(
      "Downloads the newer one; the older one stays.",
    );
  });
});
