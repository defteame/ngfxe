// SPDX-License-Identifier: MPL-2.0
// A popover (Base UI's Popover, MIT): a non-modal panel of controls beside its trigger on every device, never a sheet;
// its rows a finger's size under a finger. Focus goes in as it opens and back as it closes. Escape or a press outside
// closes it, and that press reaches nothing under it (`../outsidePress.ts`). Named by `title`; an open overlay
// (`../overlay.ts`) while drawn.

import { Popover as PopoverPrimitive } from "@base-ui/react/popover";
import {
  createContext,
  useContext,
  useEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactElement,
  type ReactNode,
} from "react";

import { usePortalContainer } from "../layout";
import { outsidePress } from "../outsidePress";
import { useOverlayRef } from "../overlay";
import { cn } from "../utils";

/** The popover's open state and its change (a press outside closes it). */
const Open = createContext<{ open: boolean; change: (open: boolean) => void }>({
  open: false,
  change: () => undefined,
});

/** Whether `el` stands in a popover (any: one opened from another is inside it). */
function inPopover(el: Element): boolean {
  return el.closest('[data-slot="popover-content"]') !== null;
}

/** The popover: `open`/`onOpenChange` to hold it from outside, else it holds itself. */
function Popover({
  open: given,
  defaultOpen = false,
  onOpenChange,
  children,
}: {
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  children: ReactNode;
}) {
  const [own, setOwn] = useState(defaultOpen);
  const open = given ?? own;
  const change = (o: boolean) => {
    if (given === undefined) setOwn(o);
    onOpenChange?.(o);
  };
  // while it is open, a press outside it is its own: it closes, and nothing under it sees that press
  const latest = useRef(change);
  useEffect(() => {
    latest.current = change;
  });
  useEffect(
    () =>
      open
        ? outsidePress(() => {
            latest.current(false);
          }, inPopover)
        : undefined,
    [open],
  );
  return (
    <Open value={{ open, change }}>
      <PopoverPrimitive.Root
        open={open}
        modal={false}
        onOpenChange={(o, details) => {
          // a press outside is ours (above): Base UI's own dismissal by it is left out
          if (!o && details.reason === "outside-press") return;
          change(o);
        }}
      >
        {children}
      </PopoverPrimitive.Root>
    </Open>
  );
}

/** What opens the popover: its child, which takes the trigger's props and ref (a button, a toolbar's button). */
function PopoverTrigger({ children }: { children: ReactElement }) {
  return <PopoverPrimitive.Trigger data-slot="popover-trigger" render={children} />;
}

/** The popover's panel beside its trigger: 8 px from the window's edges, as tall as the room there, scrolling beyond
 *  it; `title` names it, shown at its top with `heading`. */
function PopoverContent({
  title,
  heading = false,
  children,
  align = "start",
  side = "bottom",
  className,
  ref,
  ...props
}: {
  title: string;
  heading?: boolean;
  children: ReactNode;
  align?: "start" | "center" | "end";
  side?: "top" | "bottom" | "left" | "right";
  className?: string;
} & Omit<ComponentProps<"div">, "title" | "children" | "className">) {
  const container = usePortalContainer();
  const own = useOverlayRef("popover", ref);
  return (
    <PopoverPrimitive.Portal {...(container === null ? {} : { container })}>
      <PopoverPrimitive.Positioner
        side={side}
        align={align}
        sideOffset={6}
        collisionPadding={8}
        className="z-(--z-popover) outline-none"
      >
        <PopoverPrimitive.Popup
          data-slot="popover-content"
          aria-label={heading ? undefined : title}
          className={cn(
            "flex max-h-(--available-height) w-72 max-w-(--available-width) flex-col gap-2 overflow-x-hidden overflow-y-auto overscroll-contain rounded-lg border border-edge bg-popover p-3 text-body text-popover-foreground shadow-menu transition-opacity duration-(--dur) ease-(--ease-out) outline-none data-[ending-style]:opacity-0 data-[ending-style]:duration-(--dur-fast) data-[ending-style]:ease-(--ease-in) data-[starting-style]:opacity-0",
            className,
          )}
          {...props}
          ref={own}
        >
          {heading ? (
            // its heading in the section label's role, as a menu heads its group
            <PopoverPrimitive.Title className="section-label">{title}</PopoverPrimitive.Title>
          ) : null}
          {children}
        </PopoverPrimitive.Popup>
      </PopoverPrimitive.Positioner>
    </PopoverPrimitive.Portal>
  );
}

/** A line of the popover's words under its controls: what a choice does, why one is off. */
function PopoverNote({ children, className, ...props }: ComponentProps<"p">) {
  return (
    <p data-slot="popover-note" className={cn("text-note text-muted-foreground", className)} {...props}>
      {children}
    </p>
  );
}

/** Whether the popover round it is open, and its change: a command in it that is done closes it (`close`). */
function usePopover(): { open: boolean; close: () => void } {
  const { open, change } = useContext(Open);
  return {
    open,
    close: () => {
      change(false);
    },
  };
}

export { Popover, PopoverContent, PopoverNote, PopoverTrigger, usePopover };
