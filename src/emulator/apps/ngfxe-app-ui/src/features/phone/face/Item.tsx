// SPDX-License-Identifier: MPL-2.0
// A scene item's drawing by its presenter's kind (the React half; `../../../model/skin/presenter.ts` the other): a
// picture look's picture (a photo or an SVG drawing) with its screens and keys (`./PhotoPhone.tsx`), or the phone drawn
// from its face (`./DrawnPhone.tsx`).

import type { ItemProps } from "../../../model/skin/presenter";
import { DrawnPhone } from "./DrawnPhone";
import { PhotoPhone } from "./PhotoPhone";

/** One scene item, drawn as its presenter's kind draws it (a kind with no drawing of its own is drawn). */
export function Item(props: ItemProps) {
  return props.presenter.kind === "picture" ? <PhotoPhone {...props} /> : <DrawnPhone {...props} />;
}
