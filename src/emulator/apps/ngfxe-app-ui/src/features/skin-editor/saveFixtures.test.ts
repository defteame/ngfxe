// SPDX-License-Identifier: MPL-2.0
// The editor's saves as the core takes them, for the shell's test of its save (`ngfxe-app-shell`'s `tests/saves.rs`,
// over `tests/fixtures/saves/`). Each scenario is made by the editor's operations on a copy of the first built-in
// package with pictures (`my-copy`, "My copy", as the shell's tests import it) and written as what the editor sends
// (`skin.json`; `brought.json`: each file's bytes in base64, each copy by its new name and source) and what the package
// holds after (`expected.json`: the canonical manifest at the next version; `expected-files.json`: each file's
// SHA-256). Scenarios: a look added from a file (a drawing, its outlines copied from the front by the two frames), a
// picture replaced, a look made like another, a view duplicated, and a look made like another whose own look is then
// deleted.
//
// The files are held to the operations: a change to what the editor sends fails this test until they are written again
// with `NGFXE_WRITE_SAVES=1` (with the assets checked out beside the app; without them nothing is held).

import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import type { Skin5Package } from "@ngfxe/core";

import { broughtSince } from "../../model/skin-edit/brought";
import { canonicalText } from "../../model/skin-edit/canonical";
import { docOf, type NewPicture, type SkinDoc } from "../../model/skin-edit/document";
import { newPictureFile, replacePicture } from "../../model/skin-edit/pictures";
import * as ops from "../../model/skin-edit/structureOps";
import { manifestText } from "./save";

/** The repository's root, from this file. */
const ROOT = join(import.meta.dirname, "..", "..", "..", "..", "..", "..", "..");

/** The built-in packages' folder, where the assets are checked out. */
const SKINS = join(ROOT, "modules", "ngfxe-assets", "skins");

/** Where the shell's test reads the scenarios. */
const OUT = join(ROOT, "src", "emulator", "libs", "app", "ngfxe-app-shell", "tests", "fixtures", "saves");

/** The base: the first built-in package with pictures, by its folder's name (the shell's order). */
function baseFolder(): string | undefined {
  return readdirSync(SKINS)
    .filter((d) => existsSync(join(SKINS, d, "skin.json")))
    .sort()
    .find((d) => {
      const m = JSON.parse(readFileSync(join(SKINS, d, "skin.json"), "utf8")) as Skin5Package;
      return m.looks.some((l) => l.kind === "picture" && l.views.length > 0);
    });
}

/** A drawing of `w` × `h` pixels, one colour, as a new picture (the format's static profile: its root's width and
 *  height its viewBox's). */
function drawing(w: number, h: number, fill: string): NewPicture {
  const [ws, hs] = [String(w), String(h)];
  const text =
    `<svg xmlns="http://www.w3.org/2000/svg" width="${ws}" height="${hs}" viewBox="0 0 ${ws} ${hs}">` +
    `<rect width="${ws}" height="${hs}" fill="${fill}"/></svg>\n`;
  return { bytes: new TextEncoder().encode(text), format: "svg", size: [w, h] };
}

/** The rights a new picture comes with. */
const RIGHTS = { credit: "The ngfxe tests, 2026", licence: "CC0-1.0", sources: [{ url: "https://example.org/drawn" }] };

/** The outcome done, else the test fails with the refusal's words. */
function done(r: ops.OpResult): SkinDoc {
  if (ops.isRefused(r)) throw new Error(r.refused);
  return r.doc;
}

/** A file's SHA-256, in hex. */
const sha = (b: Uint8Array): string => createHash("sha256").update(b).digest("hex");

/** One scenario's files, by their names: what the editor sends for `doc` over the package as saved
 *  (`saved`, its files `files`), and what the package holds after. */
async function scenario(
  saved: SkinDoc,
  files: ReadonlyMap<string, Uint8Array>,
  doc: SkinDoc,
): Promise<Record<string, string>> {
  const more = broughtSince(doc, saved);
  const brought = await Promise.all(
    more.files.map(async (f) => ({
      name: f.name,
      bytes: Buffer.from(await f.file.arrayBuffer()).toString("base64"),
    })),
  );
  // what the package holds after: each file its manifest names, its bytes brought, copied, or its own
  const after: Record<string, string> = {};
  for (const l of doc.manifest.looks) {
    if (l.kind !== "picture") continue;
    for (const v of l.views) {
      const name = v.picture.file;
      const bytes = doc.pictures.get(name)?.bytes ?? files.get(doc.copies.get(name) ?? name);
      if (bytes === undefined) throw new Error(`the package has no ${name}`);
      after[name] = sha(bytes);
    }
  }
  const sorted = Object.fromEntries(Object.entries(after).sort(([a], [b]) => (a < b ? -1 : 1)));
  return {
    "skin.json": manifestText(doc, saved.manifest.version),
    "brought.json": `${JSON.stringify({ files: brought, copies: more.copies }, null, 2)}\n`,
    "expected.json": canonicalText({ ...doc.manifest, version: saved.manifest.version + 1 }),
    "expected-files.json": `${JSON.stringify(sorted, null, 2)}\n`,
  };
}

/** Every scenario's files, by its folder's name, over the built-in package `base`. */
async function scenarios(base: string): Promise<Record<string, Record<string, string>>> {
  const built = JSON.parse(readFileSync(join(SKINS, base, "skin.json"), "utf8")) as Skin5Package;
  const saved = docOf({ ...built, id: "my-copy", title: "My copy" });
  const files = new Map<string, Uint8Array>();
  for (const l of saved.manifest.looks) {
    if (l.kind !== "picture") continue;
    for (const v of l.views) files.set(v.picture.file, new Uint8Array(readFileSync(join(SKINS, base, v.picture.file))));
  }
  const front = { look: 0, view: 0 };
  const lists = ["screen", "key", "cap", "light", "move"] as const;
  return {
    "01-add-look-from-a-file": await scenario(
      saved,
      files,
      done(
        ops.addPictureLook(saved, {
          title: "Grey",
          front: { file: "grey-front.svg", picture: drawing(600, 1300, "#8a8a8a"), ...RIGHTS },
          copy: { from: front, lists, mode: "replace" },
        }),
      ),
    ),
    "02-replace-picture": await scenario(
      saved,
      files,
      replacePicture(saved, front, newPictureFile(saved, front, "svg"), drawing(600, 1300, "#2f6f3f"), RIGHTS),
    ),
    "03-like-another-look": await scenario(saved, files, done(ops.addLookLike(saved, 0))),
    "04-duplicate-view": await scenario(saved, files, done(ops.duplicateView(saved, front, { side: "back" }))),
    "05-like-another-look-its-own-taken-out": await scenario(
      saved,
      files,
      done(ops.deleteLook(done(ops.addLookLike(saved, 0)), 0)),
    ),
  };
}

describe("the editor's saves as the shell's test takes them", () => {
  it("are written as the editor's operations make them", async () => {
    const base = existsSync(SKINS) ? baseFolder() : undefined;
    if (base === undefined) return;
    const want = await scenarios(base);
    if (process.env.NGFXE_WRITE_SAVES === "1") {
      rmSync(OUT, { recursive: true, force: true });
      for (const [name, files] of Object.entries(want)) {
        mkdirSync(join(OUT, name), { recursive: true });
        for (const [file, text] of Object.entries(files)) writeFileSync(join(OUT, name, file), text);
      }
    }
    const have: Record<string, Record<string, string>> = {};
    if (existsSync(OUT)) {
      for (const name of readdirSync(OUT)) {
        have[name] = Object.fromEntries(
          readdirSync(join(OUT, name)).map((f) => [f, readFileSync(join(OUT, name, f), "utf8")] as const),
        );
      }
    }
    // the files as the operations make them now (`NGFXE_WRITE_SAVES=1` writes them again)
    expect(have).toEqual(want);
  });
});
