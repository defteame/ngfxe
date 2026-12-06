// SPDX-License-Identifier: MPL-2.0
// ← Home, the way back in a top bar's crumb (`./BarCrumb.tsx`): a model's page and the Skins page go Home with it; the
// running phone's bar asks first, as Stop asks.

import { ArrowLeftIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";

/** ← Home, the way back: its word hidden by `word` (on a phone-sized page by default: the arrow alone, its word its
 *  accessible name, as wide as the bar's other icons). */
export function HomeWay({ onClick, word = "@max-[30rem]/page:sr-only" }: { onClick: () => void; word?: string }) {
  return (
    <Button variant="ghost" size="sm" className="min-w-control-sm shrink-0" data-way-home="" onClick={onClick}>
      <ArrowLeftIcon /> <span className={word}>Home</span>
    </Button>
  );
}
