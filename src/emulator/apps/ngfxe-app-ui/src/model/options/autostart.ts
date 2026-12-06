// SPDX-License-Identifier: MPL-2.0
// The options `?power=KEY` starts a phone with, from the desktop's command line or a page's address.

import { MAX_SCALE } from "@ngfxe/core";

import type { PhoneOptions } from "../../core/types";

/** The options `?power=KEY` starts the phone with: `scale=N` (0 fits, 1 to `MAX_SCALE`), `look=photo|drawn`, `skin=ID`,
 *  `views=V,…`. The desktop's command line passes them
 *  (`ngfxe-desktop IMAGE --window N --look L --skin ID --views V,…`). A look given alone clears the skin. */
export function autostartOptions(search: string): Partial<PhoneOptions> {
  const q = new URLSearchParams(search);
  const o: Partial<PhoneOptions> = {};
  const scale = Number(q.get("scale") ?? "NaN");
  if (Number.isInteger(scale) && scale >= 0 && scale <= MAX_SCALE) o.scale = scale;
  const look = q.get("look");
  if (look === "photo" || look === "drawn") o.look = look;
  const skin = q.get("skin");
  if (skin !== null) o.skin = skin;
  else if (o.look !== undefined) o.skin = "";
  const views = q.get("views");
  if (views !== null) o.views = views.split(",").filter((v) => v !== "");
  return o;
}
