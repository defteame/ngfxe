// SPDX-License-Identifier: MPL-2.0
// The registry's published JSON Schema (schemas/ngfxe.registry-1.schema.json) held to the reader with a JSON Schema
// validator: the example index valid, every index the Rust reads with nothing skipped valid, every one it refuses
// whole invalid (the listing cases `cargo xtask gen ts` writes), a signature file of the format valid. The reader is
// the one definition; `cargo xtask registry check` holds the schema's ids and limits to it from the Rust side.

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import Ajv2020 from "ajv/dist/2020.js";
import { describe, expect, it } from "vitest";

import raw from "../src/generated/images-cases.json" with { type: "json" };

const root = fileURLToPath(new URL("../../../../../../", import.meta.url));
const schema = JSON.parse(readFileSync(`${root}schemas/ngfxe.registry-1.schema.json`, "utf8")) as object;
const example = JSON.parse(readFileSync(`${root}schemas/examples/registry.json`, "utf8")) as unknown;

interface ListingCase {
  name: string;
  text: string;
  error: string | null;
  prefix?: boolean;
  skipped?: string[];
  registry?: unknown;
}

const cases = (raw as unknown as { listings: ListingCase[] }).listings;
/** The cases of dies of a lay of its own, each with its parts' documents. */
const media = (raw as unknown as { media: { listings: (ListingCase & { parts: { text: string }[] })[] } }).media
  .listings;
const ajv = new Ajv2020({ allErrors: true, strict: false });
const valid = ajv.compile(schema);

function verdict(doc: unknown): string {
  return valid(doc) ? "valid" : ajv.errorsText(valid.errors);
}

describe("the registry's JSON Schema", () => {
  it("takes the example index", () => {
    expect(verdict(example)).toBe("valid");
  });

  it("takes what the reader reads whole, and refuses what it refuses", () => {
    const registries = cases.filter((c) => c.text.includes('"ngfxe.registry/'));
    const clean = registries.filter((c) => c.error === null && c.skipped?.length === 0 && c.registry !== null);
    const refused = registries.filter((c) => c.error !== null && !c.prefix);
    expect(clean.length).toBeGreaterThan(0);
    expect(refused.length).toBeGreaterThan(1);
    for (const c of clean) {
      expect(verdict(JSON.parse(c.text)), c.name).toBe("valid");
    }
    for (const c of refused) {
      expect(verdict(JSON.parse(c.text)), c.name).not.toBe("valid");
    }
    // an index whose entries the reader skips breaks the schema too
    const skipping = registries.find((c) => (c.skipped?.length ?? 0) > 3);
    expect(skipping && verdict(JSON.parse(skipping.text))).not.toBe("valid");
  });

  it("takes a die of a lay of its own as the reader does, entry by entry", () => {
    const named = (name: string) => media.find((c) => c.name === name);
    for (const name of [
      "a die of two media in its part",
      "a die of a lay of its own and no other medium in its part",
    ]) {
      const good = named(name);
      expect(good?.skipped, name).toEqual([]);
      expect(verdict(JSON.parse(good?.text ?? "")), name).toBe("valid");
      expect(verdict(JSON.parse(good?.parts[0]?.text ?? "")), name).toBe("valid");
    }
    const bad = named("every way a die of two media is skipped");
    const part = JSON.parse(bad?.parts[0]?.text ?? "") as { entries: { id: string; kind: string }[] };
    const skipped = (id: string) => bad?.skipped?.find((s) => s.startsWith(`${id}: `)) ?? null;
    let refused = 0;
    for (const e of part.entries) {
      const why = skipped(e.id);
      // what no schema can say: a lay this ngfxe does not run, a newer ngfxe, a kind of another time, a name used twice
      if (why !== null && /none this ngfxe runs|or later|does not read|listed twice/.test(why)) continue;
      const is = verdict({ ...part, entries: [e] });
      if (why === null) expect(is, e.id).toBe("valid");
      else {
        refused++;
        expect(is, `${e.id}: ${why}`).not.toBe("valid");
      }
    }
    expect(refused).toBeGreaterThan(5);
  });

  it("takes a signature file and refuses a short one", () => {
    const sig = { schema: "ngfxe.sig/1", key: "a".repeat(64), signature: "b".repeat(128) };
    expect(verdict(sig)).toBe("valid");
    expect(verdict({ ...sig, signature: "b".repeat(64) })).not.toBe("valid");
  });
});
