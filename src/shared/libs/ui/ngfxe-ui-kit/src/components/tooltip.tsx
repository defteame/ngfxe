// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Tooltip (MIT, new-york-v4) over Radix's: what an icon button does, or why a control is disabled. One
// provider at the app's root. `Tip` shows where a pointer hovers and nothing under a finger, where the control's words
// or accessible name carry it: a tooltip is never the only label. Nor does it repeat a label in sight: a control whose
// words a narrow window hides sets its `Tip` `off` while they show.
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

import * as TooltipPrimitive from "@radix-ui/react-tooltip";
import { useEffect, useRef, useState, type ComponentProps, type ReactNode } from "react";

import { useLayout, usePortalContainer } from "../layout";
import { pointerLast } from "../open-focus";
import { behindOverlay, goneWithin, onOverlays } from "../overlay";
import { cn } from "../utils";
import { FLOATING } from "./surface";

function TooltipProvider({ delayDuration = 300, ...props }: ComponentProps<typeof TooltipPrimitive.Provider>) {
  return <TooltipPrimitive.Provider delayDuration={delayDuration} {...props} />;
}

const Tooltip = TooltipPrimitive.Root;
const TooltipTrigger = TooltipPrimitive.Trigger;

function TooltipContent({
  className,
  sideOffset = 6,
  collisionPadding = 8,
  children,
  ...props
}: ComponentProps<typeof TooltipPrimitive.Content>) {
  const container = usePortalContainer();
  return (
    <TooltipPrimitive.Portal container={container}>
      <TooltipPrimitive.Content
        data-slot="tooltip-content"
        sideOffset={sideOffset}
        // clear of the window's edge, as a menu is
        collisionPadding={collisionPadding}
        className={cn(
          // the floating surface, as a menu's and a popover's: its edge, its shadow, the micro type
          FLOATING,
          "z-(--z-popover) w-fit max-w-80 origin-(--radix-tooltip-content-transform-origin) animate-in px-2 py-1 text-micro text-balance fade-in-0 data-[state=closed]:animate-out data-[state=closed]:fade-out-0",
          className,
        )}
        {...props}
      >
        {children}
      </TooltipPrimitive.Content>
    </TooltipPrimitive.Portal>
  );
}

/** A control with a tooltip: `tip` shown on hover and the keyboard's focus under a pointer (the control keeps its own
 *  accessible name), with a quieter `note` line (what a click does); under a finger, the control alone. Never for the
 *  focus an overlay gives back as it closes, nor over an overlay. `off`: not shown while the control's own words say
 *  it. `through`: the pointer goes through it, for a control that reaches past what is seen of it, to under the tip. */
function Tip({
  tip,
  note,
  children,
  side = "bottom",
  off = false,
  through = false,
}: {
  tip: ReactNode;
  note?: ReactNode;
  children: ReactNode;
  side?: "top" | "bottom" | "left" | "right";
  off?: boolean;
  through?: boolean;
}) {
  const { hover } = useLayout().pointer;
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  // whether the pointer is over it (its own events: a test's and the browser's alike)
  const over = useRef(false);
  // an overlay opened over it (a dialog, a sheet, the palette, its own menu) closes it
  useEffect(
    () =>
      onOverlays(() => {
        if (behindOverlay(trigger.current)) setOpen(false);
      }),
    [],
  );
  if (!hover) return <>{children}</>;
  return (
    <Tooltip
      open={open && !off}
      disableHoverableContent={through}
      onOpenChange={(next) => {
        const el = trigger.current;
        // shown under the pointer, or for the keyboard's focus; never for a focus given back as an overlay closes
        // (a menu's, a dialog's), nor behind an open overlay
        const asked = over.current || (!pointerLast() && !goneWithin(1000));
        setOpen(next && asked && !behindOverlay(el));
      }}
    >
      <TooltipTrigger
        asChild
        ref={trigger}
        onPointerEnter={() => {
          over.current = true;
        }}
        onPointerLeave={() => {
          over.current = false;
        }}
      >
        {children}
      </TooltipTrigger>
      <TooltipContent side={side} data-through={through ? "" : undefined}>
        {tip}
        {note === undefined ? null : <span className="block text-muted-foreground">{note}</span>}
      </TooltipContent>
    </Tooltip>
  );
}

export { Tip, Tooltip, TooltipContent, TooltipProvider, TooltipTrigger };
