// SPDX-License-Identifier: MPL-2.0
// A Java app's own icon in a tile, an app's symbol where it has none. `side`: the tile's, CSS pixels, and that of `icons`
// (none: a row's).

import { Thumb, type Thumbs } from "@ngfxe/preview";

import type { Listed } from "../../model/files/apps";

export function AppTile({ row, icons, side }: { row: Listed; icons: Thumbs; side?: number }) {
  return (
    <Thumb
      file={row.app?.icon ?? row}
      thumbs={icons}
      version={row.crc}
      symbol="jar"
      {...(side === undefined ? {} : { side })}
    />
  );
}
