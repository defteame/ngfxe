// SPDX-License-Identifier: MPL-2.0
// The page's title in Home's bar beside its way back (a model's name, *Skins*), as a crumb: a chevron after the way
// back, the title muted, never styled as a second link; whole or not at all, never cut to an ellipsis. Without room it
// gives way with its chevron (hidden, its room kept so nothing moves) and comes back once there is room; the page's own
// heading says it meanwhile. Read from its box against its words' width whenever its box changes.

import { ChevronRightIcon } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

/** The title; `className`: where it also gives way by the page's width. */
export function BarTitle({ children, className }: { children: string; className?: string }) {
  const words = useRef<HTMLSpanElement>(null);
  const [whole, setWhole] = useState(true);
  useLayoutEffect(() => {
    const el = words.current;
    if (el === null) return;
    const read = () => {
      setWhole(el.scrollWidth <= el.clientWidth + 0.5);
    };
    read();
    if (typeof ResizeObserver !== "function") return;
    const sized = new ResizeObserver(read);
    sized.observe(el);
    return () => {
      sized.disconnect();
    };
  }, [children]);
  return (
    <span
      data-bar-title={whole ? "whole" : "away"}
      aria-hidden={whole ? undefined : true}
      className={cn("flex min-w-0 items-center gap-1.5 text-muted-foreground", !whole && "invisible", className)}
    >
      <ChevronRightIcon aria-hidden="true" className="size-icon-xs shrink-0" />
      <span ref={words} className="min-w-0 overflow-hidden text-body whitespace-nowrap">
        {children}
      </span>
    </span>
  );
}
