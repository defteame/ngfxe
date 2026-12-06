// SPDX-License-Identifier: MPL-2.0
// A look's dot in its swatch's colour, its edge seen on any chip in either mode whatever the colour; a look that names
// no swatch (a person's own may not) a dot of the same size and edge in a neutral fill, so that every chip reads alike.

import type { SkinEntry } from "@ngfxe/core";
import { cn } from "@ngfxe/ui-kit/utils";

import { swatchColour } from "../../model/skin/library";

/** The dot. */
export function LookSwatch({ swatch }: { swatch: SkinEntry["swatch"] }) {
  const colour = swatchColour(swatch);
  return (
    <span
      aria-hidden="true"
      data-look-swatch={colour ?? "none"}
      className={cn(
        "size-2.5 shrink-0 rounded-full ring-1 ring-foreground/40 ring-inset",
        colour === null && "bg-muted",
      )}
      style={colour === null ? undefined : { backgroundColor: colour }}
    />
  );
}
