// SPDX-License-Identifier: MPL-2.0
// The emulator starting: the page's view until the core answers, in the start's card (`./StartCard.tsx`).

import { Spinner } from "@ngfxe/ui-kit/components/form";

import { StartCard } from "./StartCard";

export function Starting() {
  return (
    <StartCard aria-busy="true">
      <p className="flex items-center gap-2 text-body text-muted-foreground">
        <Spinner /> Starting the emulator…
      </p>
    </StartCard>
  );
}
