// SPDX-License-Identifier: MPL-2.0
// Where a built-in skin package's files are: beside the app's page, under `skins/<package>/` (`@ngfxe/core`'s
// `skinImageUrl`; `cargo xtask web` puts them there, the desktop app embeds the same). A file's name stays the same
// when its picture changes, so it is asked with a sum of its package's bytes as the query
// (`grey-front.webp?4c4a92f610`): the service worker keeps it under both (`../model/pwa/routes.ts`), and the page of a
// later build is never answered with the picture an earlier one kept. A server reads the path alone.

import { skinImageUrl } from "@ngfxe/core";

/** Each package's sum, put in by the build (`../../build/skins.ts`). */
declare const __NGFXE_SKIN_SUMS__: Readonly<Record<string, string>>;

/** The URL of the file `file` of the built-in package `pkg`, against the page's base. */
export function builtinFileUrl(
  pkg: string,
  file: string,
  base: string = document.baseURI,
  sums: Readonly<Record<string, string>> = __NGFXE_SKIN_SUMS__,
): string {
  const url = new URL(skinImageUrl({ package: pkg }, { file }), base);
  url.search = sums[pkg] ?? "";
  return url.href;
}
