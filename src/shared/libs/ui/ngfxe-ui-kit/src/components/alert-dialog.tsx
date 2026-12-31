// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's AlertDialog (MIT, new-york-v4) over Radix's: a confirmation with two buttons, the focus on Cancel as it
// opens, Escape for Cancel, no click outside and no ×. In the dialog frame's room (head 20 px from the top, the foot
// 16 px from the end, as `./dialog.tsx`'s sections); clear of the safe areas; on a phone-shaped window a sheet at the
// foot with the page's gutter, its foot stacked with the action on top (as `./dialog.tsx`). Toasts keep clear of it
// while open (`../overlay.ts`). It keeps its words until it is gone (`../closing.ts`).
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

import * as AlertDialogPrimitive from "@radix-ui/react-alert-dialog";
import type { ComponentProps } from "react";

import { CLOSING, tellsOpen, useShown } from "../closing";
import { PortalInto, useBoxRef, usePortalContainer } from "../layout";
import { closeFocus, useOverlayRef } from "../overlay";
import { cn } from "../utils";
import { buttonVariants } from "./button";
import { footOrder, LANDSCAPE_DOCK, LANDSCAPE_FOOT, useFootStacked } from "./dialog";

const AlertDialog = tellsOpen(AlertDialogPrimitive.Root);
const AlertDialogTrigger = AlertDialogPrimitive.Trigger;

/** A confirmation's width where it is not a sheet: a question's, or (`question`) one with room for its choices' words,
 *  scrolling within the window's height. */
const ALERT_SIZES = { default: "", question: "max-h-[calc(var(--view-h)-2rem)] max-w-[34rem]" } as const;

function AlertDialogContent({
  className,
  size = "default",
  onCloseAutoFocus,
  ref,
  children,
  ...props
}: ComponentProps<typeof AlertDialogPrimitive.Content> & { size?: keyof typeof ALERT_SIZES }) {
  const container = usePortalContainer();
  // overlays opened inside it are put in it: its presses and its focus are theirs
  const [boxRef, box] = useBoxRef(ref);
  const own = useOverlayRef("dialog", boxRef);
  const { shown, opening, presses } = useShown(children);
  return (
    <AlertDialogPrimitive.Portal key={opening} container={container}>
      <AlertDialogPrimitive.Overlay
        data-slot="alert-dialog-overlay"
        className="fixed inset-0 z-(--z-overlay) bg-(--scrim) data-[state=closed]:animate-out data-[state=closed]:duration-(--dur-panel-out) data-[state=closed]:ease-in data-[state=closed]:fade-out-0 data-[state=open]:animate-in data-[state=open]:duration-(--dur-panel) data-[state=open]:ease-out data-[state=open]:fade-in-0"
      />
      <AlertDialogPrimitive.Content
        data-slot="alert-dialog-content"
        className={cn(
          // its words' last lines never a word alone (`text-pretty`, which its text inherits)
          "fixed inset-0 z-(--z-overlay) m-auto grid h-fit max-h-[calc(var(--view-h)-2rem-var(--safe-top)-var(--safe-bottom))] w-full max-w-lg gap-4 overflow-y-auto overscroll-contain rounded-xl border border-edge bg-popover px-6 pt-5 pb-4 text-pretty text-popover-foreground shadow-overlay outline-none data-[state=closed]:animate-out data-[state=closed]:duration-(--dur-panel-out) data-[state=closed]:ease-in data-[state=closed]:fade-out-0 data-[state=open]:animate-in data-[state=open]:duration-(--dur-panel) data-[state=open]:ease-(--ease-spring) data-[state=open]:fade-in-0 data-[state=open]:zoom-in-98",
          "phone:inset-x-0 phone:top-auto phone:bottom-0 phone:m-0 phone:max-h-[calc(var(--view-h)-var(--safe-top)-0.5rem)] phone:max-w-none phone:rounded-b-none phone:border-x-0 phone:border-b-0 phone:px-pad phone:pt-5 phone:pb-[max(var(--safe-bottom),1rem)] phone:data-[state=closed]:slide-out-to-bottom phone:data-[state=open]:zoom-in-100 phone:data-[state=open]:slide-in-from-bottom",
          CLOSING,
          LANDSCAPE_DOCK,
          // turned on its side, its own width, capped by the window less its gutters
          "phone:landscape:max-w-[min(32rem,calc(var(--view-w)-2*var(--spacing-pad)))]",
          ALERT_SIZES[size],
          className,
        )}
        {...props}
        {...presses}
        onCloseAutoFocus={(e) => {
          closeFocus(e, own, onCloseAutoFocus);
        }}
        ref={own}
      >
        <PortalInto el={box}>{shown}</PortalInto>
      </AlertDialogPrimitive.Content>
    </AlertDialogPrimitive.Portal>
  );
}

function AlertDialogHeader({ className, ...props }: ComponentProps<"div">) {
  return <div data-slot="alert-dialog-header" className={cn("flex flex-col gap-2", className)} {...props} />;
}

function AlertDialogFooter({ className, children, ...props }: ComponentProps<"div">) {
  const stacked = useFootStacked();
  return (
    <div
      data-slot="alert-dialog-footer"
      className={cn(
        // the dialog frame's foot: its buttons 16 px over the frame's end, their top the last row's gap and 12 px more;
        // stacked on an upright phone, the confirming action on top, in the keyboard's order too
        "flex flex-row flex-wrap items-center justify-end gap-2 pt-3 phone:flex-col phone:items-stretch phone:[&>*]:w-full",
        LANDSCAPE_FOOT,
        className,
      )}
      {...props}
    >
      {footOrder(children, stacked)}
    </div>
  );
}

function AlertDialogTitle({ className, ...props }: ComponentProps<typeof AlertDialogPrimitive.Title>) {
  return (
    <AlertDialogPrimitive.Title
      data-slot="alert-dialog-title"
      className={cn("font-heading text-title font-semibold tracking-tight", className)}
      {...props}
    />
  );
}

function AlertDialogDescription({ className, ...props }: ComponentProps<typeof AlertDialogPrimitive.Description>) {
  return (
    <AlertDialogPrimitive.Description
      data-slot="alert-dialog-description"
      className={cn("text-body text-muted-foreground", className)}
      {...props}
    />
  );
}

function AlertDialogAction({
  className,
  variant = "default",
  ...props
}: ComponentProps<typeof AlertDialogPrimitive.Action> & {
  variant?: "default" | "destructive" | "outline" | "secondary";
}) {
  return <AlertDialogPrimitive.Action className={cn(buttonVariants({ variant }), className)} {...props} />;
}

function AlertDialogCancel({ className, ...props }: ComponentProps<typeof AlertDialogPrimitive.Cancel>) {
  return <AlertDialogPrimitive.Cancel className={cn(buttonVariants({ variant: "outline" }), className)} {...props} />;
}

export {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
};
