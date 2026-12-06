// SPDX-License-Identifier: MPL-2.0
// The app's frame (the kit's `AppFrame`): the top bar, the page in `main` (the page's scroller), the status bar, the
// palette over them; the keys, the announcements and the skip link.

import { type ReactNode, useState } from "react";

import { AppFrame } from "@ngfxe/ui-kit/frame/AppFrame";
import { CommandPalette } from "@ngfxe/ui-kit/patterns/command-palette";

import { href } from "../model/routes.ts";
import { useCompare, usePref } from "../store/prefs.ts";
import { useShellLayout } from "../shared/layout/ShellProvider.tsx";
import { focusWhenDrawn } from "../shared/lib/focus.ts";
import { navigate } from "../shared/lib/router.ts";
import { toggleFilters } from "../features/list/index.ts";
import { Announcer } from "./Announcer.tsx";
import { type Context, GO, HEADINGS, commands } from "./commands.ts";
import { useKeys } from "./keys.ts";
import { RouteView } from "./RouteView.tsx";
import { SkipLink } from "./SkipLink.tsx";
import { StatusBar } from "./StatusBar.tsx";
import { TopBar } from "./TopBar.tsx";
import { useRoute } from "./useRoute.ts";

/** Focuses the list's query box, going to the product types' list where the page has none. */
function search(): void {
  const box = document.querySelector<HTMLInputElement>("[data-query]");
  if (box !== null) {
    box.focus();
    box.select();
    return;
  }
  navigate(href.products());
  focusWhenDrawn("[data-query]");
}

export function Frame(): ReactNode {
  const { route, address } = useRoute();
  const [palette, setPalette] = useState(false);
  const compare = useCompare();
  const { facets } = useShellLayout();
  const [filtersShown] = usePref("filters.shown");
  const list = route.page === "products" || (route.page === "hardware" && route.part === "items");
  const ctx: Context = {
    go: (to) => navigate(to),
    search,
    filters: !list ? null : facets === "dock" && filtersShown ? "hide" : "show",
    toggleFilters,
    compared: compare.ids.length,
    clearCompare: compare.clear,
  };
  useKeys({
    palette: () => setPalette((open) => !open),
    go: (letter) => {
      const to = GO.find((g) => g.letter === letter)?.to();
      if (to === undefined) return false;
      navigate(to);
      return true;
    },
    search,
  });
  return (
    <AppFrame
      top={
        <>
          <SkipLink />
          <TopBar route={route} palette={palette} onPalette={() => setPalette(true)} />
        </>
      }
      stage={
        <main
          id="main"
          tabIndex={-1}
          data-scroller="page"
          className="flex min-h-0 min-w-0 flex-1 [scrollbar-gutter:stable] flex-col overflow-y-auto overscroll-contain outline-none"
        >
          <RouteView route={route} />
        </main>
      }
      bottom={<StatusBar />}
      overlays={
        <>
          <CommandPalette
            open={palette}
            onOpenChange={setPalette}
            placed={palette ? commands.placed("palette", ctx) : []}
            headings={HEADINGS}
            onRun={(id) => commands.execute(id, ctx, "palette")}
          />
          <Announcer route={route} address={address} />
        </>
      }
    />
  );
}
