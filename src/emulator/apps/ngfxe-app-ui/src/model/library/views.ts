// SPDX-License-Identifier: MPL-2.0
// A model page's views and their names, for the store, the tabs and the firmware forms.

/** A model page's tabs: *New from flash image* (`image`, the default) and *New from firmware files* (`package`). */
export type ModelView = "image" | "package";

/** The tabs' names, wherever a page names them. */
export const VIEW_WORDS: Record<ModelView, string> = {
  image: "New from flash image",
  package: "New from firmware files",
};
