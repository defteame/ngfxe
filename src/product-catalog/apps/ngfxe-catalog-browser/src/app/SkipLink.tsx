// SPDX-License-Identifier: MPL-2.0
// The first stop of Tab: a link past the top bar to the page itself, shown only while it has the focus.

import type { ReactNode } from "react";

import { buttonVariants } from "@ngfxe/ui-kit/components/button";
import { cn } from "@ngfxe/ui-kit/utils";

export function SkipLink(): ReactNode {
  return (
    <div className="absolute top-2 left-2 z-(--z-overlay)">
      <a
        href="#main"
        onClick={(e) => {
          e.preventDefault();
          document.getElementById("main")?.focus();
        }}
        className={cn(buttonVariants({ variant: "default", size: "sm" }), "sr-only focus-visible:not-sr-only")}
      >
        Skip to the page
      </a>
    </div>
  );
}
