// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Tabs (MIT, new-york-v4) over Radix's: arrow keys move between tabs; only the active panel renders. Looks:
// the default segmented one (a neutral raised thumb); `line` (an underline, for inspectors and detail panels); `page`
// (a page's own tabs, one height in both densities); `strip` (a sheet's tab strip, as on a phone: every tab in sight,
// an icon over a short word (`TabLabel`) where narrow, the whole name where there is room, a mark under the chosen
// one). `fill`: the tabs fill their box, the list at the top and the chosen panel scrolling under it. A `line` row
// wider than its room scrolls across with fading edges, the chosen tab kept in view by the row's own scroll.
//
// shadcn/ui's notice, as its licence asks:
//
// ```text
// Copyright (c) 2023 shadcn
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
// ```

import * as TabsPrimitive from "@radix-ui/react-tabs";
import { cva, type VariantProps } from "class-variance-authority";
import { useLayoutEffect, useState, type ComponentProps } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";

function Tabs({ className, fill = false, ...props }: ComponentProps<typeof TabsPrimitive.Root> & { fill?: boolean }) {
  return (
    <TabsPrimitive.Root
      data-slot="tabs"
      data-fill={fill ? "" : undefined}
      className={cn("group/tabs flex flex-col gap-2", fill && "h-full min-h-0 gap-0", className)}
      {...props}
    />
  );
}

const tabsListVariants = cva("group/tabs-list inline-flex w-fit items-center text-muted-foreground", {
  variants: {
    variant: {
      default: "h-control-sm justify-center rounded-md bg-tint p-0.5",
      /* a sheet's tab strip: every tab in sight, sharing the width, its hairline drawn inside it */
      strip: "@container/strip h-auto w-full shrink-0 justify-stretch bg-transparent hairline-b",
      /* a panel's or sheet's row: its hairline drawn inside it, so a wide row scrolls across (its bar hidden) and the
         chosen tab's line stands whole over the hairline */
      line: "h-control w-full shrink-0 scroll-fade-x [scrollbar-width:none] justify-start gap-1 overflow-x-auto overflow-y-hidden bg-transparent hairline-b [&::-webkit-scrollbar]:hidden",
      /* a page's own tabs (a model's page): the page's rhythm, 40 px in both densities, a neutral raised thumb */
      page: "h-auto min-h-tab-page justify-start gap-0.5 rounded-md bg-tint p-0.5",
    },
    /** On a phone's width, the tabs one under another, the list the page's width (a page's few long tabs). */
    stack: {
      never: "",
      narrow: "max-sm:grid max-sm:h-auto max-sm:w-full max-sm:grid-cols-1 max-sm:gap-1",
    },
  },
  defaultVariants: { variant: "default", stack: "never" },
});

/** Keeps the chosen tab of a scrolling row (`list`) in view, whole and clear of the row's edge fades (its scroll
 *  padding, `scroll-fade-x`'s), at once and whenever another is chosen, by the row's own scroll, never the page's.
 *  Returns the cleanup. */
function holdChosenInView(list: HTMLElement): () => void {
  const show = () => {
    const tab = list.querySelector('[data-slot="tabs-trigger"][data-state="active"]');
    if (tab === null) return;
    const css = getComputedStyle(list);
    const pad = (v: string) => (Number.isFinite(parseFloat(v)) ? parseFloat(v) : 0);
    const room = list.getBoundingClientRect();
    const left = room.left + pad(css.scrollPaddingLeft);
    const right = room.right - pad(css.scrollPaddingRight);
    const at = tab.getBoundingClientRect();
    if (at.left < left) list.scrollLeft -= left - at.left;
    else if (at.right > right) list.scrollLeft += at.right - right;
  };
  show();
  const chosen = new MutationObserver(show);
  chosen.observe(list, { subtree: true, attributes: true, attributeFilter: ["data-state"] });
  return () => {
    chosen.disconnect();
  };
}

/** `holdChosenInView` for a row while it is drawn (none: nothing held). */
function useChosenInView(list: HTMLElement | null): void {
  useLayoutEffect(() => (list === null ? undefined : holdChosenInView(list)), [list]);
}

function TabsList({
  className,
  variant = "default",
  stack,
  ref,
  ...props
}: ComponentProps<typeof TabsPrimitive.List> & VariantProps<typeof tabsListVariants>) {
  const [el, setEl] = useState<HTMLDivElement | null>(null);
  useChosenInView(variant === "line" ? el : null);
  return (
    <TabsPrimitive.List
      data-slot="tabs-list"
      data-variant={variant}
      className={cn(tabsListVariants({ variant, stack }), className)}
      ref={(node) => {
        setEl(node);
        if (typeof ref === "function") return ref(node);
        if (ref) ref.current = node;
        return undefined;
      }}
      {...props}
    />
  );
}

/** A tab, as tall as its list (a height set on the tab wins). The chosen one of a segmented or `page` list is a thumb
 *  raised on the track (`--thumb`, `--shadow-thumb`), with no line of its own; where tabs share the width (segmented,
 *  strip) its words are a step stronger, so no tab moves when another is chosen. A `page` or `line` tab is as wide as its
 *  words; a `line` or `strip` tab is marked by its line, in the text's colour as its words are: a tab takes no hue. */
function TabsTrigger({ className, ...props }: ComponentProps<typeof TabsPrimitive.Trigger>) {
  return (
    <TabsPrimitive.Trigger
      data-slot="tabs-trigger"
      className={cn(
        interactive({ focus: "inside" }),
        "relative inline-flex items-center justify-center gap-1.5 self-stretch px-2.5 text-body font-control whitespace-nowrap transition-[color,background-color,box-shadow,border-color] duration-(--dur-fast) select-none not-disabled:hover:text-foreground data-[state=active]:text-foreground",
        "group-data-[variant=default]/tabs-list:flex-1 group-data-[variant=default]/tabs-list:rounded-sm group-data-[variant=default]/tabs-list:data-[state=active]:bg-thumb group-data-[variant=default]/tabs-list:data-[state=active]:font-strong group-data-[variant=default]/tabs-list:data-[state=active]:shadow-thumb group-data-[variant=default]/tabs-list:data-[state=inactive]:not-disabled:hover:bg-track-hover group-data-[variant=default]/tabs-list:data-[state=inactive]:not-disabled:pressed:bg-pressed",
        "group-data-[variant=page]/tabs-list:h-control group-data-[variant=page]/tabs-list:rounded-sm group-data-[variant=page]/tabs-list:px-4 group-data-[variant=page]/tabs-list:data-[state=active]:bg-thumb group-data-[variant=page]/tabs-list:data-[state=active]:shadow-thumb group-data-[variant=page]/tabs-list:data-[state=inactive]:not-disabled:hover:bg-track-hover group-data-[variant=page]/tabs-list:data-[state=inactive]:not-disabled:pressed:bg-pressed",
        "group-data-[variant=strip]/tabs-list:min-h-card group-data-[variant=strip]/tabs-list:min-w-0 group-data-[variant=strip]/tabs-list:flex-1 group-data-[variant=strip]/tabs-list:flex-col group-data-[variant=strip]/tabs-list:gap-0.5 group-data-[variant=strip]/tabs-list:rounded-none group-data-[variant=strip]/tabs-list:border-b-2 group-data-[variant=strip]/tabs-list:border-transparent group-data-[variant=strip]/tabs-list:px-1 group-data-[variant=strip]/tabs-list:py-1 group-data-[variant=strip]/tabs-list:text-micro group-data-[variant=strip]/tabs-list:data-[state=active]:border-foreground group-data-[variant=strip]/tabs-list:data-[state=active]:font-strong group-data-[variant=strip]/tabs-list:data-[state=inactive]:not-disabled:hover:border-edge-hover",
        "group-data-[variant=line]/tabs-list:rounded-none group-data-[variant=line]/tabs-list:border-b-2 group-data-[variant=line]/tabs-list:border-transparent group-data-[variant=line]/tabs-list:data-[state=active]:border-foreground group-data-[variant=line]/tabs-list:data-[state=inactive]:not-disabled:hover:border-edge-hover",
        className,
      )}
      {...props}
    />
  );
}

function TabsContent({ className, ...props }: ComponentProps<typeof TabsPrimitive.Content>) {
  return (
    <TabsPrimitive.Content
      data-slot="tabs-content"
      className={cn(
        "flex-1 outline-none group-data-[fill]/tabs:min-h-0 group-data-[fill]/tabs:overflow-auto",
        className,
      )}
      {...props}
    />
  );
}

/** A tab's words in a strip (`TabsList variant="strip"`): `short` where the strip is narrow, the whole name (its
 *  children) where there is room; the whole name is always its accessible name. */
function TabLabel({ short, children }: { short: string; children: string }) {
  return (
    <>
      <span aria-hidden="true" className="max-w-full truncate @3xl/strip:hidden">
        {short}
      </span>
      <span className="sr-only @3xl/strip:not-sr-only @3xl/strip:max-w-full @3xl/strip:truncate">{children}</span>
    </>
  );
}

export { TabLabel, Tabs, TabsList, TabsTrigger, TabsContent };
