// SPDX-License-Identifier: MPL-2.0
// The running phone's files in its menu: the browser, its bar at the section's foot while the rows scroll under it. The
// menu draws its section with every report and log line of the phone; this one only as its files change, since a long
// list drawn that often holds the page up on a slow computer.

import { memo } from "react";

import { FilesBrowser } from "./FilesBrowser";
import { FilesFoot } from "./FilesFoot";
import { hasFoot, useFiles } from "./useFiles";

const Section = memo(function Section() {
  const f = useFiles("");
  return (
    <div className="flex flex-1 flex-col gap-4 [--files-ground:var(--menu-well)]">
      <FilesBrowser f={f} />
      {hasFoot(f) ? (
        // at the section's foot, over the well's own end and its shade
        <div className="sticky bottom-0 z-(--z-raised) mt-auto -mr-pad -mb-6 -ml-pad bg-(--menu-well) px-pad py-3 hairline-t">
          <FilesFoot f={f} />
        </div>
      ) : null}
    </div>
  );
});

export function FilesSection() {
  return <Section />;
}
