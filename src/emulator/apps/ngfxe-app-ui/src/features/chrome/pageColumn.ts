// SPDX-License-Identifier: MPL-2.0
// The page column of Home, a model's page and the Skins page: centred, at most the page's width, under the top bar that
// spans the window (`docs/architecture/ui.md`), its foot clear of the home indicator (the status bar stands only while
// it has something to say: `../home/HomeStatusLine.tsx`). On a phone turned on its side (a window about 390 px tall)
// the page leads with its content: a section's gap and the column's padding tighten, so its first rows show without a
// scroll.

import { cn } from "@ngfxe/ui-kit/utils";

import { useShellLayout } from "../../shared/layout/ShellProvider";

/** The column's classes on a window as tall as most, and on one turned on its side. */
const COLUMN = cn(
  "mx-auto flex w-full max-w-page-max flex-col gap-page-gap p-4 @3xl/page:p-6",
  "pb-[max(1rem,env(safe-area-inset-bottom,0px))] @3xl/page:pb-[max(1.5rem,env(safe-area-inset-bottom,0px))]",
);
const TURNED = cn(
  "gap-4 pt-3 pb-[max(0.75rem,env(safe-area-inset-bottom,0px))]",
  "@3xl/page:pt-3 @3xl/page:pb-[max(0.75rem,env(safe-area-inset-bottom,0px))]",
);

/** The page column's classes for the window the page is in. */
export function usePageColumn(): string {
  return cn(COLUMN, useShellLayout().turned && TURNED);
}
