// SPDX-License-Identifier: MPL-2.0
// A hue's icon: a faintly ringed dot of its preset's primary (`data-hue`) in the current mode, in an icon's box so the
// hue's name lines up with other rows.

import type { Hue } from "./theme";

export function HueSwatch({ hue }: { hue: Hue }) {
  return (
    <span aria-hidden="true" data-hue={hue} className="inline-grid size-icon-sm shrink-0 place-items-center">
      <span className="size-3.5 rounded-full bg-primary ring-1 ring-edge" />
    </span>
  );
}
