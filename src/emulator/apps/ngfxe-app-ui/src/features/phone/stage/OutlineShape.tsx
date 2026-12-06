// SPDX-License-Identifier: MPL-2.0
// A skin outline as an SVG shape in picture pixels (the path the skin crate drew): the lights' glows draw it, the
// keypad light clips to it.

import type { SkinOutline } from "../../../core/types";

export function OutlineShape({ outline }: { outline: SkinOutline }) {
  return <path d={outline.d} />;
}
