// SPDX-License-Identifier: MPL-2.0
// How the folders are watched: a missing originals' folder leaves the catalog and its pictures watched.
import { join } from "node:path";

import { afterAll, describe, expect, it } from "vitest";

import { cleanup, copyOfFixture, picturesOf, tempDir } from "../test/support.ts";
import { Catalog } from "./catalog/catalog.ts";
import { watchCatalog } from "./watch.ts";

afterAll(cleanup);

function watching(originals: string | null): { how: string; lines: string[] } {
  const root = copyOfFixture();
  const lines: string[] = [];
  const w = watchCatalog(new Catalog(root, picturesOf(root), originals), {
    watch: true,
    pollMs: 0,
    onChange: () => undefined,
    log: (line) => lines.push(line),
  });
  w.close();
  return { how: w.how, lines };
}

describe("watching the folders", () => {
  it("watches the catalog, its pictures and its originals", () => {
    expect(watching(tempDir())).toEqual({ how: "watched for changes", lines: [] });
  });

  it("still watches the catalog and its pictures when the originals' folder is not there", () => {
    const missing = join(tempDir(), "no-such-folder");
    expect(watching(missing)).toEqual({
      how: "watched for changes",
      lines: [`${missing} is not there: its changes are not watched`],
    });
  });
});
