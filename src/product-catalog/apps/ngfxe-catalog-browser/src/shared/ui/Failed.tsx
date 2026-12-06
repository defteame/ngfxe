// SPDX-License-Identifier: MPL-2.0
// A part read from the server that failed, with Try again.

import { RefreshCwIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";

/** A destructive callout: what failed (`children`), the server's reason, and Try again. */
export function Failed({
  error,
  onRetry,
  children,
}: {
  error: string | null;
  onRetry: () => void;
  children: ReactNode;
}): ReactNode {
  return (
    <Callout variant="destructive" role="alert" data-failed="">
      <span className="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-x-3 gap-y-2">
        <span className="min-w-0">
          {children}
          {error === null ? "." : `: ${error}.`}
        </span>
        <Button variant="outline" size="sm" onClick={onRetry}>
          <RefreshCwIcon aria-hidden="true" /> Try again
        </Button>
      </span>
    </Callout>
  );
}
