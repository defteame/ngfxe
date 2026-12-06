// SPDX-License-Identifier: MPL-2.0
// The catalog browser's app: the catalog's store, the appearance, the shell's layout, and the frame.

import { type ReactNode, useEffect } from "react";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { ThemeProvider } from "@ngfxe/ui-kit/ThemeProvider";

import type { CatalogStore } from "../store/catalog.ts";
import { CatalogProvider } from "../store/context.tsx";
import { ShellProvider } from "../shared/layout/ShellProvider.tsx";
import { Frame } from "./Frame.tsx";

export function App({ catalog }: { catalog: CatalogStore }): ReactNode {
  useEffect(() => catalog.getState().start(), [catalog]);
  return (
    <CatalogProvider store={catalog}>
      <ThemeProvider>
        <TooltipProvider>
          <ShellProvider>
            <Frame />
          </ShellProvider>
        </TooltipProvider>
      </ThemeProvider>
    </CatalogProvider>
  );
}
