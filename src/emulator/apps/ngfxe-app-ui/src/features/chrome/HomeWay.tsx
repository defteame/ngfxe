// SPDX-License-Identifier: MPL-2.0
// ← All phones, the way back to Home, the page of all phones. In a top bar's crumb (`./BarCrumb.tsx`) a model's page,
// the Skins page and the skin editor go there with it; the running phone's bar and its menu's sheet ask first, as Stop
// asks. Where a bar has no room for its words it is an icon of many, never a bare arrow, which would not say where it
// leads: the words are then its accessible name and its tooltip.

import { ArrowLeftIcon, LayoutGridIcon } from "lucide-react";
import { useRef } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";

import { ALL_PHONES } from "../../model/home/words";
import { useWordsShown } from "./wordsShown";

/** When it is its icon alone: on a phone-sized page, always or never. */
type Bare = "narrow" | "always" | "never";

/** What shows of it: the arrow with the words, or the icon. */
const PARTS: Record<Bare, { arrow: string; icon: string; words: string }> = {
  narrow: {
    arrow: "@max-[30rem]/page:hidden",
    icon: "hidden @max-[30rem]/page:block",
    words: "@max-[30rem]/page:sr-only",
  },
  always: { arrow: "hidden", icon: "", words: "sr-only" },
  never: { arrow: "", icon: "hidden", words: "" },
};

/** ← All phones. `bare`: when it is its icon alone, as wide as the bar's other icons (on a phone-sized page by
 *  default); `size`: the button's, a top bar's or a sheet's head's. */
export function HomeWay({
  onClick,
  bare = "narrow",
  size = "sm",
  className,
}: {
  onClick: () => void;
  bare?: Bare;
  size?: "sm" | "bar";
  className?: string;
}) {
  const words = useRef<HTMLSpanElement>(null);
  const shown = useWordsShown(words);
  const part = PARTS[bare];
  return (
    <Tip tip={ALL_PHONES} off={shown}>
      <Button
        variant="ghost"
        size={size}
        className={cn(size === "sm" && "min-w-control-sm", "shrink-0", className)}
        data-way-home=""
        onClick={onClick}
      >
        <ArrowLeftIcon className={part.arrow} />
        <LayoutGridIcon className={part.icon} />
        <span ref={words} className={part.words}>
          {ALL_PHONES}
        </span>
      </Button>
    </Tip>
  );
}
