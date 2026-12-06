// SPDX-License-Identifier: MPL-2.0
// A part read from the server while it is on its way.

import type { ReactNode } from "react";

import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Spinner } from "@ngfxe/ui-kit/components/form";

/** A row with a spinner and what is being read ("Reading Display…"). */
export function Waiting({ children }: { children: ReactNode }): ReactNode {
  return (
    <Empty variant="row" role="status" data-loading="">
      <span className="flex items-center gap-2">
        <Spinner size="body" /> {children}
      </span>
    </Empty>
  );
}
