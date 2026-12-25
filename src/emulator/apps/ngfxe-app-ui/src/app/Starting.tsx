// SPDX-License-Identifier: MPL-2.0
// The emulator starting: the page's view until the core answers, in the start's card (`./StartCard.tsx`). `silent`: the
// browser's database answers nothing, so the core may never start; what helps then is said in place of the wait.

import { Spinner } from "@ngfxe/ui-kit/components/form";

import { StorageSilent } from "../features/chrome/StorageSilent";
import { StartCard } from "./StartCard";

export function Starting({ silent = false }: { silent?: boolean }) {
  return (
    <StartCard aria-busy="true">
      {silent ? (
        <StorageSilent />
      ) : (
        <p className="flex items-center gap-2 text-body text-muted-foreground">
          <Spinner /> Starting the emulator…
        </p>
      )}
    </StartCard>
  );
}
