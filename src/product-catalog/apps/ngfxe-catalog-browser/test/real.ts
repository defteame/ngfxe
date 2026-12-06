// SPDX-License-Identifier: MPL-2.0
// The repository's own catalog, for the node tests that hold the code to it where it is present.
import { existsSync } from "node:fs";

import { Catalog } from "../server/catalog/catalog.ts";
import { defaultCatalog, defaultPictures } from "../server/config.ts";

/** The repository's catalog and pictures, read, or null where its folder is absent. */
export async function realCatalog(): Promise<Catalog | null> {
  if (!existsSync(defaultCatalog())) return null;
  const catalog = new Catalog(defaultCatalog(), defaultPictures());
  await catalog.refresh();
  return catalog;
}
