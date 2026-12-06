// SPDX-License-Identifier: MPL-2.0
// The views' colours: a die region's kind as its colour (the kit's die-map tokens), a verdict as its text's tone.

import type { RegionKind, VerdictDto } from "@ngfxe/fw-studio-client";

/** A region kind's colour token (the strip and the table's swatches). */
export function regionColor(k: RegionKind): string {
  return `var(--region-${k})`;
}

export function verdictClass(v: VerdictDto, required = true): string {
  if (v === "pass") return "text-success";
  if (v === "fail") return required ? "text-destructive" : "text-warning";
  return "text-muted-foreground";
}
