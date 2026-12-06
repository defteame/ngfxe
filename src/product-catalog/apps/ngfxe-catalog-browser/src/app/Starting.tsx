// SPDX-License-Identifier: MPL-2.0
// The page until the first reading arrives, and what it says if that fails: in plain words, with Try again; the
// browser's own error and how a local copy's server is started under Details, on demand.

import { RefreshCwIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyTitle } from "@ngfxe/ui-kit/components/empty";
import { Spinner } from "@ngfxe/ui-kit/components/form";

import { useCatalog, useCatalogStore } from "../store/context.tsx";
import { usePhase } from "../store/hooks.ts";

export function Starting(): ReactNode {
  const phase = usePhase();
  const error = useCatalog((s) => s.startError);
  const store = useCatalogStore();
  if (phase === "failed")
    return (
      <div className="flex flex-1 p-4" data-testid="start-failed">
        <Empty>
          <EmptyHeader>
            <EmptyTitle>The catalog did not load</EmptyTitle>
            <EmptyDescription>Its server did not answer. Try again in a moment.</EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <Button variant="outline" onClick={() => void store.getState().refresh()}>
              <RefreshCwIcon aria-hidden="true" /> Try again
            </Button>
          </EmptyContent>
          <Collapsible variant="plain" summary="Details" data-testid="start-details">
            <p className="pt-1 text-left text-note text-muted-foreground">
              {error === null || error === "" ? "" : `The browser said: ${error}. `}A copy of your own is served by{" "}
              <code>npm start</code> in{" "}
              <code>
                src/
                <wbr />
                product-catalog/
                <wbr />
                apps/
                <wbr />
                ngfxe-catalog-browser
              </code>
              .
            </p>
          </Collapsible>
        </Empty>
      </div>
    );
  return (
    <div className="grid flex-1 place-items-center p-4" aria-busy="true" data-testid="starting">
      <p className="flex items-center gap-2 text-body text-muted-foreground">
        <Spinner /> Reading the catalog…
      </p>
    </div>
  );
}
