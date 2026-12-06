// SPDX-License-Identifier: MPL-2.0
// A refresh: a new reading of what changed, and the reading kept while nothing did.
import { rmSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterAll, describe, expect, it } from "vitest";

import { addPhoto, catalogOf, cleanup, copyOfFixture, edit, fieldsOf, picturesOf } from "../../test/support.ts";

afterAll(cleanup);

/** Moves a file's modification time forward, so an edit within the clock's resolution still counts. */
function touch(path: string): void {
  const later = new Date(Date.now() + 5000);
  utimesSync(path, later, later);
}

describe("the server's way of reading", () => {
  it("parses again a file that changed, and nothing while nothing changed", async () => {
    const root = copyOfFixture();
    addPhoto(root, "dct4/a100-za1");
    edit(root, "dct4/a200-za3/facts.yaml", 'model: "A200"', "model: A200");
    const catalog = await catalogOf(root);
    expect(catalog.current.index.problems.map((p) => p.file)).toEqual(["dct4/a200-za3/facts.yaml"]);
    expect(await catalog.refresh()).toBe("unchanged");
    // an edit: read again, the file mended
    edit(root, "dct4/a200-za3/facts.yaml", "model: A200", 'model: "A200"');
    touch(join(root, "dct4/a200-za3/facts.yaml"));
    const second = await catalog.refresh();
    if (second === "unchanged") throw new Error("unchanged");
    expect(second.index.reading).toMatch(/-2$/);
    expect(second.index.problems).toEqual([]);
    expect(second.index.products.find((p) => p.id === "ZA-3")?.model).toBe("A200");
  });
});

describe("a reload", () => {
  it("keeps the reading in hand while nothing changed, and reads again what did", async () => {
    const root = copyOfFixture();
    const catalog = await catalogOf(root);
    const first = catalog.current;
    const changed = async () => (await catalog.refresh()) !== "unchanged";
    expect(first.index.reading).toMatch(/-1$/);
    expect(await catalog.refresh()).toBe("unchanged");
    expect(catalog.current).toBe(first);
    expect(catalog.cells("parts.fm")?.["ZA-1"]?.[0]?.value).toBe("an FM-ONE stereo receiver");
    expect(catalog.deepText()["ZA-1"]).toContain("fm-one");

    // an edit: a new reading, with the cached columns and text made again
    edit(root, "dct4/a100-za1/facts.yaml", "an FM-ONE stereo receiver", "an FM-TWO stereo receiver");
    touch(join(root, "dct4/a100-za1/facts.yaml"));
    const second = await catalog.refresh();
    expect(second).not.toBe("unchanged");
    expect(catalog.current).toBe(second);
    expect(catalog.current.index.reading).toMatch(/-2$/);
    expect(catalog.cells("parts.fm")?.["ZA-1"]?.[0]?.value).toBe("an FM-TWO stereo receiver");
    expect(catalog.deepText()["ZA-1"]).toContain("fm-two");
    expect(await changed()).toBe(false);

    // a file that stops parsing is a problem in the next reading, gone once the file is mended
    edit(root, "hardware.yaml", "schema: 7", "schema: three");
    touch(join(root, "hardware.yaml"));
    expect(await changed()).toBe(true);
    const broken = catalog.current.index;
    expect(broken.reading).toMatch(/-3$/);
    expect(broken.problems[0]).toMatchObject({ level: "error", file: "hardware.yaml" });
    expect(broken.inventory.items).toEqual([]);
    expect(broken.products).toHaveLength(12);
    edit(root, "hardware.yaml", "schema: three", "schema: 7");
    touch(join(root, "hardware.yaml"));
    expect(await changed()).toBe(true);
    expect(catalog.current.index.problems).toEqual([]);

    // a picture added, a picture replaced under its name, a folder removed: each a change
    addPhoto(root, "dct4/a100-za1");
    expect(await changed()).toBe(true);
    expect(fieldsOf(catalog.current.index.products.find((p) => p.id === "ZA-1"))).toMatchObject({ photo: "own" });
    writeFileSync(join(picturesOf(root), "dct4/a100-za1/lead.webp"), new Uint8Array([1, 2, 3]));
    expect(await changed()).toBe(true);
    rmSync(join(root, "dct3/3000-xa1"), { recursive: true });
    expect(await changed()).toBe(true);
    expect(catalog.current.index.products.map((p) => p.id)).not.toContain("XA-1");
    expect(catalog.current.index.reading).toMatch(/-7$/);
  });
});
