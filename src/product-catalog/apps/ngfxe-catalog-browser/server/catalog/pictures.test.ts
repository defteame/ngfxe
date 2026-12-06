// SPDX-License-Identifier: MPL-2.0
// The pictures: a type's own lead, a related type's, a record with no file, and each picture's version.
import { rmSync } from "node:fs";
import { join } from "node:path";

import { afterAll, describe, expect, it } from "vitest";

import {
  addPhoto,
  addPhotos,
  catalogOf,
  cleanup,
  copyOfFixture,
  edit,
  fieldsOf,
  picturesOf,
  sharePhoto,
} from "../../test/support.ts";

afterAll(cleanup);

describe("the photos", () => {
  it("shows a type's own picture, a related type's, and says where a record has no file", async () => {
    const root = copyOfFixture();
    addPhoto(root, "dct4/a100-za1", 300, 600);
    sharePhoto(root, "dct4/a110-za2", "ZA-1");
    sharePhoto(root, "dct4/a200-za3", "ZB-10");
    addPhoto(root, "bb5/n10-ya100");
    rmSync(join(picturesOf(root), "bb5/n10-ya100/lead.webp"));
    const catalog = await catalogOf(root);
    const { index } = catalog.current;
    const row = (id: string) => index.products.find((p) => p.id === id);
    const lead = { src: "dct4/a100-za1/lead.webp", v: "abcdef012345", w: 300, h: 600 };
    expect(row("ZA-1")?.picture).toEqual(lead);
    expect(fieldsOf(row("ZA-1"))).toMatchObject({
      photo: "own",
      photo_of: "ZA-1",
      photo_kind: "Nokia press photo",
      photo_view: "front",
    });
    expect(row("ZA-2")?.picture).toEqual(lead);
    expect(fieldsOf(row("ZA-2"))).toMatchObject({ photo: "shared", photo_of: "ZA-1" });
    expect(row("ZA-3")?.picture).toBeNull();
    expect(fieldsOf(row("ZA-3"))).toMatchObject({ photo: "none", photo_of: null });
    expect(fieldsOf(row("YA-100"))).toMatchObject({ photo: "none" });
    expect(fieldsOf(row("ZC-5"))).toMatchObject({ photo: "none" });
    expect(index.files.photos).toBe(1);
    expect(index.problems.map((p) => `${p.file} ${p.at ?? ""}: ${p.message}`).sort()).toEqual([
      "bb5/n10-ya100/facts.yaml photos[0].file: records the picture `bb5/n10-ya100/lead.webp`, which is not in the pictures' folder: add the file, or remove its record",
      "dct4/a200-za3/facts.yaml photos[0].same_as: shows the pictures of `ZB-10`, which has none: give it a picture, or name another type",
    ]);
    expect(catalog.picture("dct4/a100-za1", "dct4/a100-za1/lead.webp")).toEqual({
      file: "dct4/a100-za1/lead.webp",
      v: "abcdef012345",
      w: 300,
      h: 600,
    });
    expect(catalog.picture("dct4/a100-za1", "dct4/a100-za1/lead-original.tif")).toBeNull();
    expect(catalog.picture("dct4/a110-za2", "dct4/a100-za1/lead.webp")).toBeNull();
    expect(catalog.picture("dct4/a110-za2", "dct4/a110-za2/lead.webp")).toBeNull();
    expect(catalog.picture("dct4/nowhere", "dct4/nowhere/lead.webp")).toBeNull();
    expect(catalog.product("ZA-2")?.photo_of).toBe("ZA-1");
  });

  it("versions a picture by its record's digest, else by its size and time", async () => {
    const root = copyOfFixture();
    addPhoto(root, "dct4/a100-za1");
    addPhoto(root, "dct4/a200-za3");
    edit(
      root,
      "dct4/a200-za3/facts.yaml",
      '    file_sha256: "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"\n',
      "",
    );
    const catalog = await catalogOf(root);
    expect(catalog.product("ZA-1")?.pictures[0]?.v).toBe("abcdef012345");
    const lead = catalog.product("ZA-3")?.pictures[0];
    expect(lead?.v).toMatch(/^\d+-\d+$/);
    expect(catalog.current.index.products.find((p) => p.id === "ZA-3")?.picture?.v).toBe(lead?.v);
  });

  it("has every picture in the pictures' folder (no Git LFS) and its original held outside", async () => {
    const root = copyOfFixture();
    addPhotos(root, "dct4/a100-za1");
    const catalog = await catalogOf(root);
    const detail = catalog.product("ZA-1");
    expect(detail?.files).toEqual(["builds.yaml", "facts.yaml"]);
    expect(detail?.pictures.map((p) => p.file)).toEqual(["dct4/a100-za1/back.webp", "dct4/a100-za1/lead.webp"]);
    expect(detail).not.toHaveProperty("unfetched");
    expect(catalog.picture("dct4/a100-za1", "dct4/a100-za1/back.webp")?.file).toBe("dct4/a100-za1/back.webp");
    expect(catalog.current.index.files.photos).toBe(2);
    expect(catalog.current.index.problems).toEqual([]);
  });
});
