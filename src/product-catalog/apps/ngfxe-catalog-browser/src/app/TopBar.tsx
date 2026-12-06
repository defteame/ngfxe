// SPDX-License-Identifier: MPL-2.0
// The bar over the page: the product's name (the page's `h1`, a link to the overview), the page links, the palette's
// hint and Settings.

import type { ReactNode } from "react";

import { ProductName } from "@ngfxe/brand/wordmark";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { PaletteHint } from "@ngfxe/ui-kit/components/palette-hint";
import { cn } from "@ngfxe/ui-kit/utils";

import { type Route, href } from "../model/routes.ts";
import { useShellLayout } from "../shared/layout/ShellProvider.tsx";
import { Link } from "../shared/ui/Link.tsx";
import { PageNav } from "./PageNav.tsx";
import { SettingsMenu } from "./SettingsMenu.tsx";

export function TopBar({
  route,
  palette,
  onPalette,
}: {
  route: Route;
  palette: boolean;
  onPalette: () => void;
}): ReactNode {
  const { finger } = useShellLayout();
  return (
    <header
      data-top-bar=""
      className="@container flex h-chrome-top-bar min-w-0 shrink-0 items-center gap-2 px-3 pb-px hairline-b select-none"
    >
      <h1 className="flex shrink-0">
        <Link
          to={href.overview()}
          page
          className={cn(
            // the wordmark keeps its own size: no icon size from the control's
            interactive({ hit: true, icon: "none" }),
            "flex items-center rounded-sm after:-inset-x-1 after:-inset-y-[max(0px,(var(--spacing-target)_-_100%)/2)]",
          )}
        >
          <ProductName product="product catalog" compact />
        </Link>
      </h1>
      <PageNav route={route} />
      <div className="ml-auto flex shrink-0 items-center gap-1">
        <PaletteHint open={palette} onOpen={onPalette} from="5xl" showKeys={!finger} />
        <SettingsMenu />
      </div>
    </header>
  );
}
