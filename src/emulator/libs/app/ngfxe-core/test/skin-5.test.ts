// SPDX-License-Identifier: MPL-2.0
// The skin format's schema (schemas/ngfxe.skin-5.schema.json) held to the reader with a JSON Schema validator: every
// built-in package's manifest and every ngfxe.skin/5 manifest among ngfxe-skin's fixtures valid, the fixture of every
// field among them, which ngfxe-skin's tests read and hold to name every field of the schema; each case
// of the refused packages (tests/fixtures/v5/refused.json, which ngfxe-skin's tests show the reader refusing in the
// words each names) invalid with the error each names; and the
// format's TypeScript types (src/generated/skin-5.ts, which `cargo xtask gen ts` writes from the schema) describe what
// the schema takes: a package written against them -- each kind of look, each spelling of a point, a pose given as a
// list -- compiles, and the schema holds it valid.

import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import Ajv2020 from "ajv/dist/2020.js";
import { describe, expect, it } from "vitest";

import type { Skin5Look, Skin5Package, Skin5View } from "../src/generated/skin-5.ts";

const root = fileURLToPath(new URL("../../../../../../", import.meta.url));
const schema = JSON.parse(readFileSync(join(root, "schemas/ngfxe.skin-5.schema.json"), "utf8")) as object;
const fixtures = join(root, "src/emulator/libs/app/ngfxe-skin/tests/fixtures/v5");
const allFixtures = join(root, "src/emulator/libs/app/ngfxe-skin/tests/fixtures");
const builtIns = join(root, "modules/ngfxe-assets/skins");

// strict, but for a tuple's closing `items`
const ajv = new Ajv2020({ allErrors: true, strict: true, strictTuples: false });
const valid = ajv.compile(schema);

const verdict = (doc: unknown): string => (valid(doc) ? "valid" : ajv.errorsText(valid.errors));

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

/** Every `.json` file under `dir`. */
function jsonFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? jsonFiles(path) : name.endsWith(".json") ? [path] : [];
  });
}

const readJson = (path: string): unknown => JSON.parse(readFileSync(path, "utf8"));

interface RefusedCase {
  name: string;
  reason: string;
  reader: string;
  schema: { keyword: string; at: string };
  set?: Record<string, Json>;
  remove?: string[];
}

const isObject = (v: Json | undefined): v is Record<string, Json> =>
  typeof v === "object" && v !== null && !Array.isArray(v);

/** A JSON pointer's parent and its last key. */
function parent(doc: Json, pointer: string): [Json, string] {
  const parts = pointer
    .split("/")
    .slice(1)
    .map((p) => p.replaceAll("~1", "/").replaceAll("~0", "~"));
  const last = parts.pop() ?? "";
  let at: Json = doc;
  for (const p of parts) {
    const next: Json | undefined = Array.isArray(at) ? at[Number(p)] : isObject(at) ? at[p] : undefined;
    if (next === undefined) throw new Error(`${pointer}: not in the base`);
    at = next;
  }
  return [at, last];
}

/** refused.json's base with a case's change (as ngfxe-skin's tests make it). */
function changed(base: Json, c: RefusedCase): Json {
  const doc = structuredClone(base);
  for (const [pointer, value] of Object.entries(c.set ?? {})) {
    const [at, key] = parent(doc, pointer);
    if (Array.isArray(at)) at[Number(key)] = value;
    else if (isObject(at)) at[key] = value;
    else throw new Error(`${pointer}: no field there`);
  }
  for (const pointer of c.remove ?? []) {
    const [at, key] = parent(doc, pointer);
    if (!isObject(at) || !(key in at)) throw new Error(`${pointer}: not in the base`);
    Reflect.deleteProperty(at, key);
  }
  return doc;
}

const front: Skin5View = {
  side: "front",
  pose: ["open", "closed"],
  picture: {
    file: "front.svg",
    credit: "A. Person, 2026",
    licence: "CC-BY-4.0",
    sources: [{ url: "https://example.org" }],
  },
  frame: [0, 0, 400, 800],
  scale: 8.73,
  screens: [{ display: "main", rect: [100, 100, 200, 160], rotate: 90 }],
  keys: [
    {
      key: "5",
      pinned: false,
      outline: [
        [170, 400, 6],
        [230, 400, 6],
        { at: [230, 440], in: [0, -10], out: [-20, 5], smooth: true },
        [170, 440],
      ],
    },
  ],
  caps: [
    {
      keys: ["up", "down"],
      pinned: true,
      outline: [
        [170, 280],
        [230, 280],
        [230, 370],
      ],
    },
  ],
  lights: [
    {
      light: "keypad",
      glow: 8,
      outline: [
        [100, 400],
        [300, 400],
        [300, 600],
      ],
    },
  ],
  moves: [
    {
      to: "closed",
      outline: [
        [0, 0],
        [400, 0],
        [400, 40],
      ],
    },
  ],
};

const looks: Skin5Look[] = [
  { kind: "picture", id: "photo", title: "Photo", views: [front] },
  { kind: "generic", id: "palette", title: "Palette", colours: { body_top: "#101010", key: "#d8dce2" } },
  { kind: "model", id: "model", title: "Model", model: { file: "phone.glb", credit: "A. Person", licence: "CC0-1.0" } },
];

const sample: Skin5Package = {
  schema: "ngfxe.skin/5",
  id: "typed",
  title: "A package written against the types",
  version: 1,
  author: "ngfxe",
  fits: ["AB-12"],
  looks,
};

describe("the skin format's JSON Schema and its types", () => {
  it("takes every built-in package's manifest", () => {
    const manifests = readdirSync(builtIns)
      .map((id) => join(builtIns, id, "skin.json"))
      .filter((p) => existsSync(p));
    expect(manifests.length).toBeGreaterThan(0);
    for (const p of manifests) expect(verdict(readJson(p)), p).toBe("valid");
  });

  it("takes every ngfxe.skin/5 manifest among the reader's fixtures", () => {
    const manifests = jsonFiles(allFixtures).filter((p) => {
      const doc = readJson(p);
      return typeof doc === "object" && doc !== null && (doc as { schema?: unknown }).schema === "ngfxe.skin/5";
    });
    expect(manifests.map((p) => p.slice(allFixtures.length + 1).replaceAll("\\", "/"))).toEqual(
      expect.arrayContaining(["drawn-phone/skin.json", "v5/every-field.json"]),
    );
    for (const p of manifests) expect(verdict(readJson(p)), p).toBe("valid");
  });

  it("takes the fixture of every field", () => {
    const doc: unknown = JSON.parse(readFileSync(join(fixtures, "every-field.json"), "utf8"));
    expect(verdict(doc)).toBe("valid");
  });

  it("refuses each refused case with the error it names, and takes their base", () => {
    const refused = JSON.parse(readFileSync(join(fixtures, "refused.json"), "utf8")) as {
      base: Json;
      cases: RefusedCase[];
    };
    expect(verdict(refused.base)).toBe("valid");
    expect(refused.cases.length).toBeGreaterThanOrEqual(30);
    for (const c of refused.cases) {
      const doc = changed(refused.base, c);
      expect(valid(doc), c.name).toBe(false);
      const errors = (valid.errors ?? []).map((e) => `${e.keyword} at ${e.instancePath}`);
      expect(errors, c.name).toContain(`${c.schema.keyword} at ${c.schema.at}`);
    }
  });

  it("takes a package written against the types", () => {
    expect(verdict(sample)).toBe("valid");
  });

  it("refuses a point of none of the three spellings, and a fourth number", () => {
    const point = (p: unknown): string =>
      verdict({
        ...sample,
        looks: [{ ...looks[0], views: [{ ...front, keys: [{ key: "5", outline: [p, [0, 0], [1, 1]] }] }] }],
      });
    expect(point([1, 2])).toBe("valid");
    expect(point([1, 2, 0])).not.toBe("valid");
    expect(point([1, 2, 3, 4])).not.toBe("valid");
    expect(point({ at: [1, 2], bow: 3 })).not.toBe("valid");
    expect(point([65536, 0])).not.toBe("valid");
  });
});
