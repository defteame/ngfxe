// SPDX-License-Identifier: MPL-2.0
// What a top bar holds beside the name, as a crumb: after a rule, a way back (`./HomeWay.tsx`: ← Home), then the
// page's title (`./BarTitle.tsx`). Home's bar draws it on a model's page and the Skins page; the running phone's bar
// draws its way back alone (the phone's name is in that bar's middle), its Home asking as Stop asks.

import type { ReactNode } from "react";

import { Separator } from "@ngfxe/ui-kit/components/form";
import { cn } from "@ngfxe/ui-kit/utils";

import { BarTitle } from "./BarTitle";

/** The rule, then `children` (a way back) and `title` after it, whole or not at all. `title` gives way by `away`: on a
 *  phone-sized page by default (the page has its own heading), else where its own box has no room (`BarTitle`).
 *  `kept`: the crumb keeps its whole width, so a bar short of room runs past its end and gives way by its own order
 *  (`./giveWay.ts`) before the title does. */
export function BarCrumb({
  children,
  title,
  away = "@max-[30rem]/page:hidden",
  kept = false,
}: {
  children: ReactNode;
  title?: string | undefined;
  away?: string;
  kept?: boolean;
}) {
  return (
    <>
      {/* none on a phone-sized window, where what follows is the way back's arrow alone */}
      <Separator length="short" orientation="vertical" className="mx-1.5 @max-[30rem]/page:hidden" />
      {/* what is beside the name gives way first on a narrow window (its title whole or not at all), never its way back:
          beside a title the part is a grid whose least width is the way back's own (`min-w-min`), its word whole
          wherever it shows; the bar's other parts give way for it. A way back alone keeps the arrow's width at least */}
      <div
        className={cn(
          "items-center overflow-hidden",
          title === undefined
            ? "flex min-w-control-sm gap-1.5"
            : "grid min-w-min grid-cols-[max-content_minmax(0,1fr)]",
          kept ? "shrink-0" : "shrink",
        )}
        data-bar-crumb=""
      >
        {children}
        {title === undefined ? null : <BarTitle className={cn("ml-1.5", away)}>{title}</BarTitle>}
      </div>
    </>
  );
}
