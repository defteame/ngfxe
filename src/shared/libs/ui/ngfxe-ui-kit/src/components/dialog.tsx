// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Dialog (MIT, new-york-v4) over Radix's: focus kept inside, Escape closes, the rest of the page inert for
// assistive technology. Clear of the safe areas; on a phone-shaped window a sheet at the foot with the page's gutter.
// The close button sits on the title's line (the title keeps clear of it), its hit area a 44 px square under a finger.
// Outside a sheet its width is its `size`'s; `grows` keeps the top fixed while the body grows (on a phone, full height
// from the start). The frame never scrolls (`overflow-clip`); the body does. In a window too low for that (`low:`) the
// frame scrolls as one.
//
// The frame (`layout="sections"`): a head, a scrolling body (`DialogBody`) and a foot (a secondary action at its
// start, the dismiss and the primary at its end; on a phone stacked with the primary on top, or a `pair` side by side),
// each edge to edge with its own padding, with hairlines under the head and over the foot only while the body scrolls.
// An info dialog closes by its × at desktop widths and by a full-width Close at its foot on a phone
// (`DialogCloseFooter`). `layout="plain"` pads its parts itself. `beside` places it at the window's left over an
// undimmed page (for a dialog whose work shows on the page). Toasts keep clear of it while open (`../overlay.ts`), and
// it keeps its words until it is gone (`../closing.ts`). Most dialogs use the pattern's simpler API
// (`../patterns/dialog.tsx`).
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

import * as DialogPrimitive from "@radix-ui/react-dialog";
import { XIcon } from "lucide-react";
import { cva, type VariantProps } from "class-variance-authority";
import { Children, cloneElement, Fragment, isValidElement, useState, type ComponentProps, type ReactNode } from "react";

import { CLOSING, tellsOpen, useShown } from "../closing";
import { focusRoom, useFocusKept } from "../focus-room";
import { PortalInto, useBoxRef, usePortalContainer, useWindowLayout } from "../layout";
import { openFocus } from "../open-focus";
import { closeFocus, useOverlayRef } from "../overlay";
import { useSnugScroll } from "../snug-scroll";
import { cn } from "../utils";
import { Button } from "./button";
import { interactive } from "./interactive";

const Dialog = tellsOpen(DialogPrimitive.Root);
const DialogTrigger = DialogPrimitive.Trigger;
const DialogPortal = DialogPrimitive.Portal;
const DialogClose = DialogPrimitive.Close;

function DialogOverlay({ className, ...props }: ComponentProps<typeof DialogPrimitive.Overlay>) {
  return (
    <DialogPrimitive.Overlay
      data-slot="dialog-overlay"
      className={cn(
        "fixed inset-0 z-(--z-overlay) bg-(--scrim) data-[state=closed]:animate-out data-[state=closed]:duration-(--dur-panel-out) data-[state=closed]:ease-in data-[state=closed]:fade-out-0 data-[state=open]:animate-in data-[state=open]:duration-(--dur-panel) data-[state=open]:ease-out data-[state=open]:fade-in-0",
        className,
      )}
      {...props}
    />
  );
}

/** A phone turned on its side: the dialog's sheet at its size's width (`LANDSCAPE_SIZES`: width is what that window
 *  has, height what it lacks), centred and lifted off the window's foot as a card with every edge in sight, as tall as
 *  its content or the window less a margin at each end; its buttons side by side, as wide as a finger needs. The same
 *  docked motion as on an upright phone. */
const LANDSCAPE_DOCK =
  "phone:landscape:top-2 phone:landscape:bottom-2 phone:landscape:mx-auto phone:landscape:mt-auto phone:landscape:rounded-b-xl phone:landscape:border-x phone:landscape:border-b phone:landscape:max-h-[calc(var(--view-h)-1rem)]";
const LANDSCAPE_FOOT = "phone:landscape:flex-row phone:landscape:[&>*]:w-auto phone:landscape:[&>*]:flex-1";

/** In a low window (a phone on its side with its keyboard up) the head and the foot would leave the body no room: the
 *  frame scrolls as one there, its body at its whole height. */
const LOW_FRAME = "low:overflow-y-auto low:overscroll-contain";
const LOW_BODY = "low:flex-none low:overflow-visible low:mask-none";

/** Whether a foot stands stacked: on an upright phone-shaped window (`phone:flex-col`), unless it stays a row
 *  (`stacks` false: a `pair`). */
function useFootStacked(stacks = true): boolean {
  const { viewport, orientation } = useWindowLayout();
  return stacks && viewport === "phone" && orientation === "portrait";
}

/** A foot's buttons one by one, a fragment's own among them (a page's `footer={<>…</>}`), each keyed by where it
 *  stands, so the order can be turned without losing one. */
function buttonsOf(children: ReactNode, at = ""): ReactNode[] {
  return Children.toArray(children).flatMap((c) => {
    if (!isValidElement<{ children?: ReactNode }>(c)) return [c];
    const key = `${at}${c.key ?? ""}`;
    return c.type === Fragment ? buttonsOf(c.props.children, `${key}/`) : [cloneElement(c, { key })];
  });
}

/** A foot's buttons in the order they are drawn: stacked, the primary (written last) on top and the dismiss under it,
 *  so the keyboard meets them top to bottom as they stand; in a row as written. */
function footOrder(children: ReactNode, stacked: boolean): ReactNode[] {
  const kids = buttonsOf(children);
  return stacked ? kids.reverse() : kids;
}

/** A dialog's width outside a sheet (a phone-shaped window's sheet is the window's width, or the bottom sheet's on a
 *  phone turned). */
const DIALOG_SIZES = {
  /** a few lines and their links (a card or two) */
  small: "max-w-md",
  /** a form's or a question's */
  default: "max-w-lg",
  /** a question with room for its choices' words */
  question: "max-w-136",
  /** a preview, a list to choose from */
  wide: "max-w-xl",
  /** a form of several parts */
  form: "max-w-2xl",
  /** a reading: the log, the credits */
  reading: "max-w-3xl",
  /** a text to edit (the key map) */
  code: "max-w-[min(64rem,calc(var(--view-w)-4*var(--spacing-pad)))]",
} as const;

/** Each size's width on a phone turned on its side, capped by the window less its gutters. */
const LANDSCAPE_SIZES = {
  small: "phone:landscape:max-w-[min(28rem,calc(var(--view-w)-2*var(--spacing-pad)))]",
  default: "phone:landscape:max-w-[min(32rem,calc(var(--view-w)-2*var(--spacing-pad)))]",
  question: "phone:landscape:max-w-[min(34rem,calc(var(--view-w)-2*var(--spacing-pad)))]",
  wide: "phone:landscape:max-w-[min(36rem,calc(var(--view-w)-2*var(--spacing-pad)))]",
  form: "phone:landscape:max-w-[min(42rem,calc(var(--view-w)-2*var(--spacing-pad)))]",
  reading: "phone:landscape:max-w-[min(48rem,calc(var(--view-w)-2*var(--spacing-pad)))]",
  code: "phone:landscape:max-w-[min(64rem,calc(var(--view-w)-2*var(--spacing-pad)))]",
} as const satisfies Record<keyof typeof DIALOG_SIZES, string>;

/** A dialog whose top stays where it opened: its place, and the most it may grow to. */
const TOP_KEPT =
  "mx-auto mt-[max(var(--spacing-pad),var(--view-h)*0.08)] mb-auto max-h-[calc(var(--view-h)-max(var(--spacing-pad),var(--view-h)*0.08)-var(--spacing-pad)-var(--safe-top)-var(--safe-bottom))]";

const dialogLayout = cva("", {
  variants: {
    /** Its parts in its padding (`plain`), or the frame (`sections`; on a phone, only the home indicator's room under
     *  its foot). On a phone turned on its side the plain foot is padded as its head, a sectioned head a step
     *  tighter. */
    layout: {
      plain: "phone:landscape:pb-5",
      sections: "gap-0 p-0 phone:p-0 phone:pb-(--safe-bottom)",
    },
    /** At the window's left, the page beside it seen (the overlay does not dim it). */
    beside: { false: "", true: "left-4" },
    /** Keeps its top where it opened while the body grows (a list, a form whose parts open); on a phone, full height
     *  from the start, or, a short `form`'s, no higher than the form: a full sheet would stand half empty. */
    grows: {
      false: "m-auto",
      true: `${TOP_KEPT} phone:h-full`,
      form: TOP_KEPT,
    },
  },
  // at the left: no room shared out on that side (on a phone, the sheet's own place)
  compoundVariants: [{ beside: true, className: "ml-0" }],
  defaultVariants: { layout: "plain", beside: false, grows: false },
});

function DialogContent({
  className,
  children,
  showCloseButton = true,
  overlayClassName,
  size = "default",
  layout = "plain",
  beside = false,
  grows = false,
  onOpenAutoFocus,
  onCloseAutoFocus,
  ref,
  ...props
}: ComponentProps<typeof DialogPrimitive.Content> &
  VariantProps<typeof dialogLayout> & {
    showCloseButton?: boolean;
    overlayClassName?: string;
    /** Its width where it is no sheet. */
    size?: keyof typeof DIALOG_SIZES;
  }) {
  const container = usePortalContainer();
  // overlays opened inside it (a menu's action sheet) are put in it: its presses and its focus are theirs
  const [boxRef, box] = useBoxRef(ref);
  const own = useOverlayRef("dialog", boxRef);
  useFocusKept(box);
  const { shown, opening, presses } = useShown(children);
  return (
    <DialogPortal key={opening} container={container}>
      <DialogOverlay className={cn(beside === true && "bg-transparent backdrop-blur-none", overlayClassName)} />
      <DialogPrimitive.Content
        data-slot="dialog-content"
        data-layout={layout}
        className={cn(
          // its words' last lines never a word alone (`text-pretty`, which its text inherits)
          "group/dialog fixed inset-0 z-(--z-overlay) flex h-fit max-h-[calc(var(--view-h)-2rem-var(--safe-top)-var(--safe-bottom))] w-full flex-col gap-4 overflow-clip rounded-xl border border-edge bg-popover p-6 text-pretty text-popover-foreground shadow-overlay outline-none data-[state=closed]:animate-out data-[state=closed]:duration-(--dur-panel-out) data-[state=closed]:ease-in data-[state=closed]:fade-out-0 data-[state=open]:animate-in data-[state=open]:duration-(--dur-panel) data-[state=open]:ease-(--ease-spring) data-[state=open]:fade-in-0 data-[state=open]:zoom-in-98",
          CLOSING,
          DIALOG_SIZES[size],
          // on a phone-shaped window a sheet at the bottom: the whole width, the page's gutter at its sides, the home
          // indicator's room below it; on a phone turned on its side, its size's width, centred
          "phone:inset-x-0 phone:top-auto phone:bottom-0 phone:m-0 phone:max-h-[calc(var(--view-h)-var(--safe-top)-0.5rem)] phone:max-w-none phone:rounded-b-none phone:border-x-0 phone:border-b-0 phone:px-pad phone:pt-5 phone:pb-[max(var(--safe-bottom),1.25rem)] phone:data-[state=closed]:slide-out-to-bottom phone:data-[state=open]:zoom-in-100 phone:data-[state=open]:slide-in-from-bottom",
          LANDSCAPE_DOCK,
          LANDSCAPE_SIZES[size],
          LOW_FRAME,
          dialogLayout({ layout, beside, grows }),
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
        {showCloseButton ? (
          // the close centred on the title's first line (a box that line's height at the head's top padding), its focus
          // ring inside, since a sectioned frame's edge would cut one outside
          <div className="absolute top-6 right-4 flex h-(--text-title--line-height) items-center group-data-[layout=sections]/dialog:top-5 phone:top-5 group-data-[layout=sections]/dialog:phone:landscape:top-3">
            <DialogPrimitive.Close
              data-slot="dialog-close"
              aria-label="Close"
              className={cn(
                interactive({ hit: true, focus: "inside" }),
                "inline-flex size-control-sm items-center justify-center rounded-md text-muted-foreground transition-colors duration-(--dur-fast) hover:overlay-hover hover:text-foreground pressed:overlay-pressed",
              )}
            >
              <XIcon aria-hidden="true" />
            </DialogPrimitive.Close>
          </div>
        ) : null}
      </DialogPrimitive.Content>
    </DialogPortal>
  );
}

function DialogHeader({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      data-slot="dialog-header"
      className={cn(
        "flex shrink-0 flex-col gap-2 [&>[data-slot=dialog-title]]:pr-[calc(var(--spacing-control-sm)+0.25rem)]",
        "group-data-[layout=sections]/dialog:px-6 group-data-[layout=sections]/dialog:pt-5 group-data-[layout=sections]/dialog:pb-4 group-data-[layout=sections]/dialog:phone:px-pad group-data-[layout=sections]/dialog:phone:landscape:pt-3 group-data-[layout=sections]/dialog:phone:landscape:pb-3",
        // the line under the head while the kit's body scrolls (an inset shadow, so it moves nothing); always where the
        // body is a page's own (something stands between the head and the foot); none on a head with no body, whose
        // floating edge is its one line
        "group-has-[[data-slot=dialog-body][data-overflow]]/dialog:hairline-b group-data-[layout=sections]/dialog:group-not-has-[[data-slot=dialog-body]]/dialog:not-[:last-child]:not-has-[+[data-slot=dialog-footer]]:border-b",
        className,
      )}
      {...props}
    />
  );
}

/** The frame's body: it scrolls, its edges fading where more lies beyond (`../snug-scroll.ts`); its end padding is the
 *  largest hit band its last row can carry before a foot, else the frame's own room (an info dialog at desktop
 *  widths). */
function DialogBody({ className, ref, ...props }: ComponentProps<"div">) {
  const [el, setEl] = useState<HTMLDivElement | null>(null);
  useSnugScroll(el);
  useFocusKept(el);
  return (
    <div
      data-slot="dialog-body"
      // a control the keyboard focuses at its scrolled edge brought clear, its ring whole
      {...focusRoom}
      ref={(node) => {
        setEl(node);
        if (typeof ref === "function") return ref(node);
        if (ref) ref.current = node;
        return undefined;
      }}
      className={cn(
        "min-h-0 flex-1 scroll-fade overflow-auto overscroll-contain px-6 pt-4 pb-6 phone:px-pad",
        "group-has-[[data-slot=dialog-footer]:not([data-phone-only])]/dialog:pb-[max(0.25rem,var(--spacing-hit-text),var(--spacing-hit))] phone:group-has-[[data-slot=dialog-footer]]/dialog:pb-[max(0.25rem,var(--spacing-hit-text),var(--spacing-hit))]",
        LOW_BODY,
        className,
      )}
      {...props}
    />
  );
}

/** The foot: `start`, a secondary action (or a muted note with a disabled primary's reason) at its start; its
 *  children, the dismiss then the primary, at its end. On a phone stacked full width with the primary on top; a `pair`
 *  (the dismiss and the primary alone) shares one row there. */
function DialogFooter({
  className,
  start,
  pair = false,
  children,
  ...props
}: ComponentProps<"div"> & { start?: ReactNode; pair?: boolean }) {
  const stacked = useFootStacked(!pair);
  const lead =
    start === undefined || start === null ? null : (
      <div
        data-slot="dialog-footer-start"
        className={cn(
          // a note in the secondary words; an action (a button) in its own colour, and stacked at phone width as the
          // foot's other buttons are: full width, under them; a note over the primary it explains
          "mr-auto flex min-w-0 items-center gap-2 text-note text-muted-foreground has-[[data-slot=button]]:text-foreground",
          "phone:flex-col phone:items-stretch phone:not-has-[[data-slot=button]]:-order-1 phone:[&>[data-slot=button]]:w-full",
        )}
      >
        {start}
      </div>
    );
  return (
    <div
      data-slot="dialog-footer"
      className={cn(
        "flex shrink-0 flex-row flex-wrap items-center justify-end gap-2 phone:flex-col phone:items-stretch phone:[&>*]:w-full",
        "group-data-[layout=sections]/dialog:px-6 group-data-[layout=sections]/dialog:py-4 group-data-[layout=sections]/dialog:phone:px-pad",
        "group-has-[[data-slot=dialog-body][data-overflow]]/dialog:hairline-t",
        LANDSCAPE_FOOT,
        pair && "phone:flex-row phone:flex-nowrap phone:[&>*]:w-auto phone:[&>*]:flex-1",
        className,
      )}
      {...props}
    >
      {/* stacked, the start's action under the others (a note drawn over them by its order); in a row, first */}
      {stacked ? null : lead}
      {footOrder(children, stacked)}
      {stacked ? lead : null}
    </div>
  );
}

/** An info dialog's foot: nothing at desktop widths, where its × closes it; on a phone, a full-width Close (a
 *  full-height sheet's × is out of reach in its far corner). */
function DialogCloseFooter({ className }: { className?: string }) {
  return (
    <DialogFooter data-phone-only="" className={cn("hidden phone:flex", className)}>
      <DialogClose asChild>
        <Button variant="outline">Close</Button>
      </DialogClose>
    </DialogFooter>
  );
}

function DialogTitle({ className, ...props }: ComponentProps<typeof DialogPrimitive.Title>) {
  return (
    <DialogPrimitive.Title
      data-slot="dialog-title"
      className={cn("font-heading text-title font-semibold tracking-tight", className)}
      {...props}
    />
  );
}

function DialogDescription({ className, ...props }: ComponentProps<typeof DialogPrimitive.Description>) {
  return (
    <DialogPrimitive.Description
      data-slot="dialog-description"
      className={cn("text-body text-muted-foreground", className)}
      {...props}
    />
  );
}

export {
  Dialog,
  DialogBody,
  DialogClose,
  DialogCloseFooter,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogOverlay,
  DialogPortal,
  DialogTitle,
  DialogTrigger,
  footOrder,
  LANDSCAPE_DOCK,
  LANDSCAPE_FOOT,
  LOW_BODY,
  LOW_FRAME,
  useFootStacked,
};
