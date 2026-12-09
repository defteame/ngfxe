// SPDX-License-Identifier: MPL-2.0
// A flash image's name, one spelling on every page, a variant by its name.

import type { ImageCard, Support } from "../../core/types";
import { firmwareOf } from "./models";

/** A flash image's name: *firmware · revision* on its model's page (`short`), with the model elsewhere; one no model
 *  identifies, by its file (a die cache's by its build: every die's file is `final.nor`). */
export function imageName(i: ImageCard, short = false, support: Support | null = null): string {
  if (i.product === "") return i.build !== "" ? i.build : (i.key.split(/[\\/]/).pop() ?? i.key);
  // the firmware as the factory's table names its build; a non-reference variant by name (*V 06.34 · Euro E*)
  const variant = i.variant ? ` · ${i.variant.name}` : "";
  const rest = `${firmwareOf(support, i.build, i.firmware)}${variant}${i.revision !== "" ? ` · ${i.revision}` : ""}`;
  return short ? rest : `${i.model} · ${rest}`;
}

/** The file name *Export flash image* proposes for a snapshot: the phone's name and the snapshot's, without what no file
 *  name takes (`My 6220 Snapshot of 2026-09-30 14-13 UTC.nor`). */
export function snapshotImageName(phone: string, snapshot: string): string {
  const safe = `${phone} ${snapshot}`
    .replace(/[<>:"/\\|?*\p{Cc}]+/gu, "-")
    .replace(/\s+/g, " ")
    .trim();
  return `${safe === "" ? "image" : safe}.nor`;
}

/** The file name *Export flash image* proposes: product, firmware (as the pages spell it) and variant
 *  (`RH-20 V 04.08.nor`), else the image's own file name; letters, digits, spaces, dots, dashes and underscores only.
 */
export function imageFileName(i: ImageCard | undefined, key: string, firmware = i?.firmware ?? ""): string {
  const own = key.split(/[\\/]/).pop() ?? "image.nor";
  const stem =
    i && i.product !== ""
      ? `${i.product} ${firmware}${i.variant ? ` ${i.variant.name}` : ""}`
      : own.replace(/\.[^.]*$/, "");
  const safe = stem
    .replace(/[^A-Za-z0-9 ._-]+/g, "-")
    .replace(/\s+/g, " ")
    .trim();
  return `${safe === "" ? "image" : safe}.nor`;
}
