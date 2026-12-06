// SPDX-License-Identifier: MPL-2.0
// The menu's Developer section: what *Show developer options* shows, a group each.

import { DeveloperGroup } from "../../developer";
import { DitherControls } from "../panels/DitherControls";
import { DitherReset } from "../panels/DitherReset";

/** The Developer section: a `DeveloperGroup` per developer-only control set, now the stage's dither
 *  (`../panels/DitherControls.tsx`); nothing while the options are off. */
export function DeveloperTab() {
  return (
    <div className="flex flex-col gap-5" data-developer-section="">
      <DeveloperGroup title="Dither" actions={<DitherReset />}>
        <DitherControls />
      </DeveloperGroup>
    </div>
  );
}
