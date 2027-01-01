// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Sheet (MIT, new-york-v4): a Radix dialog that slides in from an edge, its content and close button clear
// of the safe areas (`viewport-fit=cover`: a home-screen app, a notch in landscape); the close button's hit area a
// 44 px square under a finger. Every side the one modal surface (the popover's fill, the floating edge on its inner
// side, the overlay's shadow; from the foot, round top corners); from the right (a phone's configuration, its
// snapshots) the whole width of a phone's window. Its parts are the dialog's frame (`./dialog.tsx`): `SheetHeader`,
// `SheetBody` (it alone scrolls; in a window too low for that the sheet scrolls as one) and `SheetFooter`, with
// hairlines under the head and over the foot only while the body scrolls. Toasts keep clear of it while open
// (`../overlay.ts`), and it keeps its words until it is gone (`../closing.ts`). A sheet from the left may stand in from
// the window's edges (`inset`: below a bar left in sight, beside a rail) and carry its close in its own head
// (`close={false}`, a `SheetClose` there).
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

import * as SheetPrimitive from "@radix-ui/react-dialog";
import { XIcon } from "lucide-react";
import { useState, type ComponentProps } from "react";

import { tellsOpen, useShown } from "../closing";
import { useFocusKept } from "../focus-room";
import { PortalInto, useBoxRef, usePortalContainer } from "../layout";
import { openFocus } from "../open-focus";
import { closeFocus, useOverlayRef } from "../overlay";
import { useSnugScroll } from "../snug-scroll";
import { cn } from "../utils";
import { footOrder, LANDSCAPE_FOOT, LOW_BODY, LOW_FRAME, useFootStacked } from "./dialog";
import { interactive } from "./interactive";

const Sheet = tellsOpen(SheetPrimitive.Root);

/** How far a sheet stands in from the window's edges: `top` (it and its scrim, a bar above staying in sight); `start`
 *  (from its side's edge, a rail beside it under the scrim). The safe area on that edge is then the bar's or rail's. */
interface SheetInset {
  top?: string | undefined;
  start?: string | undefined;
}

function SheetContent({
  className,
  children,
  side = "right",
  inset,
  close = true,
  onOpenAutoFocus,
  onCloseAutoFocus,
  ref,
  style,
  ...props
}: ComponentProps<typeof SheetPrimitive.Content> & {
  side?: "right" | "left" | "bottom";
  inset?: SheetInset | undefined;
  /** Its own close at its top end; false where its head carries one (`SheetClose`). */
  close?: boolean;
}) {
  const container = usePortalContainer();
  // overlays opened inside it (a row's action sheet) are put in it: its presses and its focus are theirs
  const [boxRef, box] = useBoxRef(ref);
  const own = useOverlayRef("dialog", boxRef);
  useFocusKept(box);
  const { shown, opening, presses } = useShown(children);
  const top = side === "bottom" ? undefined : inset?.top;
  const start = side === "bottom" ? undefined : inset?.start;
  return (
    <SheetPrimitive.Portal key={opening} container={container}>
      <SheetPrimitive.Overlay
        data-slot="sheet-overlay"
        style={top === undefined ? undefined : { top }}
        className="fixed inset-0 z-(--z-overlay) bg-(--scrim) data-[state=closed]:animate-out data-[state=closed]:duration-(--dur-panel-out) data-[state=closed]:fade-out-0 data-[state=open]:animate-in data-[state=open]:duration-(--dur-panel) data-[state=open]:fade-in-0"
      />
      <SheetPrimitive.Content
        data-slot="sheet-content"
        style={top === undefined && start === undefined ? style : { ...style, top, [side]: start }}
        className={cn(
          "group/sheet fixed z-(--z-overlay) flex flex-col overflow-clip border-edge bg-popover pb-(--safe-bottom) text-popover-foreground shadow-overlay data-[state=closed]:animate-out data-[state=closed]:duration-(--dur-panel-out) data-[state=closed]:ease-in data-[state=open]:animate-in data-[state=open]:duration-(--dur-panel) data-[state=open]:ease-out",
          top === undefined && "pt-(--safe-top)",
          side !== "bottom" && (top === undefined ? "inset-y-0 h-full" : "bottom-0"),
          side === "right" &&
            "right-0 w-[min(24rem,calc(100%-2.5rem))] border-l data-[state=closed]:slide-out-to-right data-[state=open]:slide-in-from-right max-sm:w-full max-sm:border-l-0",
          side === "right" && start === undefined && "pr-(--safe-right)",
          side === "left" &&
            "left-0 w-[min(24rem,calc(100%-2.5rem))] border-r data-[state=closed]:slide-out-to-left data-[state=open]:slide-in-from-left",
          side === "left" && start === undefined && "pl-(--safe-left)",
          side === "bottom" &&
            "inset-x-0 bottom-0 max-h-[calc(var(--view-h)*0.85)] rounded-t-xl border-x border-t pt-0 pr-(--safe-right) pl-(--safe-left) data-[state=closed]:slide-out-to-bottom data-[state=open]:slide-in-from-bottom",
          LOW_FRAME,
          className,
        )}
        {...props}
        {...presses}
        onOpenAutoFocus={(e) => {
          openFocus(e, box, onOpenAutoFocus);
        }}
        onCloseAutoFocus={(e) => {
          closeFocus(e, own, onCloseAutoFocus);
        }}
        ref={own}
      >
        <PortalInto el={box}>{shown}</PortalInto>
        {close ? <SheetCorner /> : null}
      </SheetPrimitive.Content>
    </SheetPrimitive.Portal>
  );
}

/** A sheet's close at its top end, centred on the title's first line (a box that line's height at the head's top
 *  padding: the kit's, else 1rem), its focus ring inside so the sheet's top edge never cuts it. */
function SheetCorner() {
  return (
    <div className="absolute top-[calc(1rem+var(--safe-top))] right-[calc(1rem+var(--safe-right))] flex h-(--text-title--line-height) items-center group-has-[[data-slot=sheet-header]]/sheet:top-[calc(1.25rem+var(--safe-top))]">
      <SheetPrimitive.Close
        aria-label="Close"
        data-slot="sheet-close"
        className={cn(
          interactive({ hit: true, focus: "inside" }),
          "inline-flex size-control-sm items-center justify-center rounded-md text-muted-foreground transition-colors hover:overlay-hover hover:text-foreground pressed:overlay-pressed",
        )}
      >
        <XIcon aria-hidden="true" />
      </SheetPrimitive.Close>
    </div>
  );
}

/** What closes a sheet from inside it (its head's close, where it has no corner close: `asChild` lends it to a kit
 *  button). */
const SheetClose = SheetPrimitive.Close;

/** A sheet's head: its title (clear of the close) and a line under it; a hairline under it while the body scrolls. */
function SheetHeader({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      data-slot="sheet-header"
      className={cn(
        "flex shrink-0 flex-col gap-2 px-6 pt-5 pb-4 phone:px-pad [&>[data-slot=sheet-title]]:pr-[calc(var(--spacing-control-sm)+0.25rem)]",
        "group-has-[[data-slot=sheet-body][data-overflow]]/sheet:hairline-b",
        className,
      )}
      {...props}
    />
  );
}

/** A sheet's body: it alone scrolls, its edges fading where more lies beyond (`../snug-scroll.ts`); before a foot its
 *  end padding is the largest hit band its last row can carry. */
function SheetBody({ className, ref, ...props }: ComponentProps<"div">) {
  const [el, setEl] = useState<HTMLDivElement | null>(null);
  useSnugScroll(el);
  return (
    <div
      data-slot="sheet-body"
      ref={(node) => {
        setEl(node);
        if (typeof ref === "function") return ref(node);
        if (ref) ref.current = node;
        return undefined;
      }}
      className={cn(
        "min-h-0 flex-1 scroll-fade overflow-auto overscroll-contain px-6 pt-4 pb-6 phone:px-pad",
        "group-has-[[data-slot=sheet-footer]]/sheet:pb-[max(0.25rem,var(--spacing-hit-text),var(--spacing-hit))]",
        LOW_BODY,
        className,
      )}
      {...props}
    />
  );
}

/** A sheet's foot, the dialog's (`./dialog.tsx`'s `DialogFooter`); a hairline over it while the body scrolls. On an
 *  upright phone stacked full width, the primary on top (the keyboard's order too); a `pair` (an editor's Cancel and
 *  Save) stays one row, and on a phone turned on its side every foot is one row, its buttons sharing the width (height
 *  is what that window lacks). */
function SheetFooter({ className, pair = false, children, ...props }: ComponentProps<"div"> & { pair?: boolean }) {
  const stacked = useFootStacked(!pair);
  return (
    <div
      data-slot="sheet-footer"
      className={cn(
        "flex shrink-0 flex-row flex-wrap items-center justify-end gap-2 px-6 py-4 phone:flex-col phone:items-stretch phone:px-pad phone:[&>*]:w-full",
        "group-has-[[data-slot=sheet-body][data-overflow]]/sheet:hairline-t",
        LANDSCAPE_FOOT,
        pair && "phone:flex-row phone:flex-nowrap phone:[&>*]:w-auto phone:[&>*]:flex-1",
        className,
      )}
      {...props}
    >
      {footOrder(children, stacked)}
    </div>
  );
}

/** A sheet's title: the dialogs' (15 px, semibold), so an overlay's title is one size wherever it opens. */
function SheetTitle({ className, ...props }: ComponentProps<typeof SheetPrimitive.Title>) {
  return (
    <SheetPrimitive.Title
      data-slot="sheet-title"
      className={cn("font-heading text-title font-semibold tracking-tight", className)}
      {...props}
    />
  );
}

function SheetDescription({ className, ...props }: ComponentProps<typeof SheetPrimitive.Description>) {
  return (
    <SheetPrimitive.Description
      data-slot="sheet-description"
      className={cn("text-body text-muted-foreground", className)}
      {...props}
    />
  );
}

export { Sheet, SheetBody, SheetClose, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle };
export type { SheetInset };
