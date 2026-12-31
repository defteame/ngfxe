// SPDX-License-Identifier: MPL-2.0
// The bottom sheet (Base UI's Drawer, MIT) for all that comes up from the window's foot: a panel a finger drags
// (`surface="panel"`, with its handle) and a menu's action sheet under a finger (`surface="actions"`). Modal, on the
// sheets' one surface (the popover's fill, the floating edge, the overlay's shadow, round top corners). It rises
// on the panels' spring, follows a drag, closes on a drag down or a flick and stops at `snapPoints`; one drawn already
// open (the page around it was drawn anew) stands there at once. A press outside belongs to the sheet
// (`../outsidePress.ts`) unless another overlay stands over it, or it is on a toast, which takes it. Named by `title`;
// an action sheet draws its own title (`BottomSheetTitle`). On its way out it shows what it last showed open, as tall as
// it was, and takes no press (`../closing.ts`).
//
// On a page on its side a sheet from the foot has all of the width and little of the height. There the caller may have it
// at a `side` of the page: a panel as tall as the page and about as wide as a phone, which comes from that side, goes
// back to it on a drag or a flick, and leaves what it is about in sight beside it.

import { Drawer as DrawerPrimitive } from "@base-ui/react/drawer";
import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";

import { Open, useShown } from "../closing";
import { useFrame } from "../frame";
import { usePortalContainer } from "../layout";
import { openOverlays, overlayRef } from "../overlay";
import { onToast, outsidePress } from "../outsidePress";
import { cn } from "../utils";
import { useSheetDrag } from "./sheetDrag";

/** Where a sheet stands: at the page's foot, or at a side of it. */
type SheetSide = "bottom" | "left" | "right";

/** A detent: a share of the window's height (0 to 1), or pixels. */
type Detent = number;

/** The sheet's own surface, as its root knows it (a press outside asks it). */
const Surface = createContext<RefObject<HTMLDivElement | null> | null>(null);

const Side = createContext<SheetSide>("bottom");

/** Where the sheet round this stands. */
const useSheetSide = (): SheetSide => useContext(Side);

/** Whether the sheet was drawn already open and its first frame isn't out yet. */
const DrawnOpen = createContext(false);

/** True from a first render with `open` until its first frame is out: the sheet's detent is known only once it is
 *  measured, and a sheet that was open before moves nowhere on the way there. */
function useDrawnOpen(open: boolean): boolean {
  const [drawn, setDrawn] = useState(open);
  useEffect(() => {
    if (!drawn) return;
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => {
        setDrawn(false);
      });
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [drawn]);
  return drawn;
}

interface BottomSheetProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  snapPoints?: readonly Detent[];
  side?: SheetSide;
  children: ReactNode;
}

/** The sheet: `open`/`onOpenChange` hold it from outside; `snapPoints`, its detents, the first where it
 *  opens (none: as tall as its content); `side`, where it stands (a side's has no detents). One open as its side
 *  changes is drawn anew at the other and stands there at once. */
function BottomSheet({ side = "bottom", ...props }: BottomSheetProps) {
  return <SheetAt key={side} side={side} {...props} />;
}

function SheetAt({ open, onOpenChange, snapPoints, side, children }: BottomSheetProps & { side: SheetSide }) {
  const surface = useRef<HTMLDivElement | null>(null);
  const drawnOpen = useDrawnOpen(open);
  // a press outside while open closes the sheet and goes no further, unless it lands on the sheet or on an overlay over
  // it (a dialog, a menu); the latest `onOpenChange` is read through a ref, so re-renders keep the listener
  const change = useRef(onOpenChange);
  useEffect(() => {
    change.current = onOpenChange;
  });
  useEffect(() => {
    if (!open) return;
    return outsidePress(
      () => {
        change.current(false);
      },
      (el) => {
        const own = surface.current;
        if (own?.contains(el) === true) return true;
        return openOverlays().some((o) => o.el !== own);
      },
    );
  }, [open]);
  const turned = useFrame().turn !== 0;
  useSheetDrag(surface, open, turned || side !== "bottom", side, () => {
    change.current(false);
  });
  return (
    <Surface value={surface}>
      <DrawerPrimitive.Root
        open={open}
        onOpenChange={(o, why) => {
          // an Escape a dialog over the sheet took (it prevents its default) closes that dialog alone; a press on a
          // toast is the toast's
          if (!o && why.reason === "escape-key" && why.event.defaultPrevented) {
            why.cancel();
            return;
          }
          if (!o && why.reason === "outside-press" && onToast(why.event.target)) {
            why.cancel();
            return;
          }
          onOpenChange(o);
        }}
        swipeDirection={side === "bottom" ? "down" : side}
        {...(snapPoints === undefined || side !== "bottom"
          ? {}
          : { snapPoints: [...snapPoints], defaultSnapPoint: snapPoints[0] ?? null })}
      >
        <Side value={side}>
          <DrawnOpen value={drawnOpen}>
            <Open value={open}>{children}</Open>
          </DrawnOpen>
        </Side>
      </DrawerPrimitive.Root>
    </Surface>
  );
}

/** What opens the sheet (its child, rendered as it, with what a wrapper gives it: a tooltip's trigger). */
function BottomSheetTrigger({
  children,
  ...props
}: { children: ReactElement } & Omit<ComponentProps<"button">, "children">) {
  return <DrawerPrimitive.Trigger render={children} {...props} />;
}

/** An action sheet's title, drawn by its content (a panel's is said by `BottomSheetContent`). */
function BottomSheetTitle({ className, children }: { className?: string; children: ReactNode }) {
  return <DrawerPrimitive.Title className={className}>{children}</DrawerPrimitive.Title>;
}

/** How a sheet at the foot, or at a side, lies and moves: it comes from there and goes back. */
const LIES: Record<SheetSide, string> = {
  bottom:
    "w-full max-w-lg [transform:translateY(calc(var(--drawer-snap-point-offset)+var(--drawer-swipe-movement-y)+var(--page-drag,0px)))] data-[ending-style]:sheet-away-bottom data-[starting-style]:sheet-away-bottom phone:max-w-none",
  // as wide as a phone that stands, never much over half of the page
  right:
    "h-full w-[clamp(20rem,calc(25rem+var(--sheet-out)),55%)] [transform:translateX(calc(var(--drawer-swipe-movement-x)+var(--page-drag,0px)))] data-[ending-style]:sheet-away-right data-[starting-style]:sheet-away-right",
  left: "h-full w-[clamp(20rem,calc(25rem+var(--sheet-out)),55%)] [transform:translateX(calc(var(--drawer-swipe-movement-x)+var(--page-drag,0px)))] data-[ending-style]:sheet-away-left data-[starting-style]:sheet-away-left",
};

/** What of a sheet's edges the glass keeps (`--sheet-left`, `--sheet-right`, `--sheet-foot`). One at a side stands at
 *  the device's own foot: on a page that turned itself the home indicator's room is all kept; where the system turned
 *  the page the room there is only as wide as the one at the camera, and a control's width of it is used, as the page's
 *  bar does. */
const EDGES: Record<SheetSide, string> = {
  bottom: "sheet-edges-bottom",
  right: "sheet-edges-right",
  left: "sheet-edges-left",
};
const OUT = {
  turned: { right: "[--sheet-out:var(--safe-right)]", left: "[--sheet-out:var(--safe-left)]" },
  window: {
    right: "[--sheet-out:max(0px,calc(var(--safe-right)-var(--spacing-control)))]",
    left: "[--sheet-out:max(0px,calc(var(--safe-left)-var(--spacing-control)))]",
  },
} as const;

/** The sheet's surface: `title` (its accessible name) and `description` for assistive technology, `children` drawn.
 *  `surface`: a panel (its own surface and, unless told `handle={false}`, the handle a finger drags it by; `tall`, as
 *  tall as the window allows with the detents showing its top, else as tall as its content; at a side it has no handle
 *  and is as tall as the page) or an action sheet (no surface: its content's cards, which draw its title). `bleed`: its
 *  parts' grounds and lines run to its edges, and each keeps clear of what the glass keeps there itself (`px-sheet` for
 *  `px-pad`, `--sheet-foot`), else the panel does. Focus on open and close: `initialFocus`, `finalFocus` (Base UI's).
 *  `slots`: its surface's and scrim's `data-slot` names, for tests and scenes. */
function BottomSheetContent({
  title,
  description,
  surface = "panel",
  tall = false,
  handle = true,
  bleed = false,
  initialFocus,
  finalFocus,
  slots,
  className,
  children,
  ...data
}: {
  title: string;
  description?: string;
  surface?: "panel" | "actions";
  tall?: boolean;
  handle?: boolean;
  bleed?: boolean;
  initialFocus?: RefObject<HTMLElement | null> | boolean;
  finalFocus?: RefObject<HTMLElement | null> | boolean | (() => HTMLElement | null | boolean);
  slots?: { surface?: string; scrim?: string };
  className?: string;
  children: ReactNode;
  [data: `data-${string}`]: string | undefined;
}) {
  // where the kit's overlays go (a density's own subtree), else the page's body: Base UI's portal waits while given none
  const container = usePortalContainer();
  const own = useContext(Surface);
  const drawnOpen = useContext(DrawnOpen);
  const side = useSheetSide();
  const { shown, presses } = useShown(children);
  const panel = surface === "panel";
  // on a turned page and at a side the drag is the kit's own (`./sheetDrag.ts`)
  const turned = useFrame().turn !== 0;
  // the overlays open: a panel is a drawer, an action sheet a menu (`../overlay.ts`)
  const ref = useMemo(() => overlayRef<HTMLDivElement>(panel ? "drawer" : "menu", own ?? undefined), [panel, own]);
  return (
    <DrawerPrimitive.Portal {...(container === null ? {} : { container })}>
      <DrawerPrimitive.Backdrop
        data-slot={slots?.scrim ?? "drawer-scrim"}
        className={cn(
          "fixed inset-0 z-(--z-overlay) transition-opacity duration-(--dur-panel) ease-(--ease-out) data-[ending-style]:opacity-0 data-[starting-style]:opacity-0 data-[swiping]:duration-0",
          // beside a panel at a side stands what it changes: seen, a third of the shade over it
          side === "bottom" ? "bg-(--scrim)" : "bg-scrim-beside",
        )}
      />
      <DrawerPrimitive.Viewport
        className={cn(
          "fixed inset-0 z-(--z-overlay) flex",
          side === "bottom" ? "items-end justify-center" : side === "right" ? "justify-end" : "justify-start",
        )}
      >
        <DrawerPrimitive.Popup
          ref={ref}
          data-slot={slots?.surface ?? "drawer"}
          {...data}
          {...presses}
          {...(turned || side !== "bottom" ? { "data-base-ui-swipe-ignore": "" } : {})}
          {...(initialFocus === undefined ? {} : { initialFocus })}
          {...(finalFocus === undefined
            ? {}
            : {
                // a page's own say gives way to a window opened since, which has the keyboard (as `closeFocus`; the
                // sheet asks while it is still drawn)
                finalFocus: typeof finalFocus === "function" ? () => !ref.openedOver() && finalFocus() : finalFocus,
              })}
          className={cn(
            "relative flex flex-col transition-transform duration-(--dur-panel) ease-(--ease-spring) outline-none data-[ending-style]:duration-(--dur-panel-out) data-[ending-style]:ease-(--ease-in) data-[swiping]:duration-0 data-[swiping]:select-none",
            LIES[side],
            side === "bottom" ? null : OUT[turned ? "turned" : "window"][side],
            panel
              ? cn(
                  // clipped at its corners, never a scroller of its own: found text brought to the window's middle would
                  // move its head out of sight, and a finger could not bring it back
                  "min-w-0 overflow-clip border-edge bg-popover text-popover-foreground shadow-overlay",
                  side === "bottom"
                    ? "rounded-t-xl border-x border-t"
                    : cn("pt-(--safe-top)", side === "right" ? "rounded-l-xl border-l" : "rounded-r-xl border-r"),
                  bleed
                    ? EDGES[side]
                    : side === "bottom"
                      ? "pr-(--safe-right) pl-(--safe-left)"
                      : side === "right"
                        ? "pr-(--sheet-out)"
                        : "pl-(--sheet-out)",
                  // tall: at a detent below the window's height it stands lower by its offset and its content is that
                  // much shorter (the sheet's own offset, not inherited), so it ends at the window's foot
                  side !== "bottom"
                    ? null
                    : tall
                      ? "h-[calc(var(--view-h)-var(--safe-top)-1rem)] pb-(--drawer-snap-point-offset)"
                      : "max-h-[calc(var(--view-h)-var(--safe-top)-1rem)]",
                )
              : // on a page on its side as wide as a dialog there, clear of the camera
                "mx-auto max-h-[calc(var(--view-h)-var(--safe-top)-2rem)] gap-2 px-2 pb-[max(var(--safe-bottom),0.5rem)] phone:landscape:max-w-[min(32rem,calc(var(--view-w)-2*var(--spacing-pad)))]",
            drawnOpen && "transition-none",
            // a finger's way across is the sheet's, the one down is its rows'
            side !== "bottom" && "[touch-action:var(--pan-down)] **:[touch-action:var(--pan-down)]",
            turned &&
              side === "bottom" &&
              "**:data-[slot=drawer-handle]:touch-none **:data-[slot=panel-header]:touch-none",
            className,
          )}
        >
          {panel ? (
            <>
              {handle && side === "bottom" ? <SheetHandle slot="drawer-handle" /> : null}
              <DrawerPrimitive.Title className="sr-only">{title}</DrawerPrimitive.Title>
            </>
          ) : null}
          {description === undefined ? null : (
            <DrawerPrimitive.Description className="sr-only">{description}</DrawerPrimitive.Description>
          )}
          <DrawerPrimitive.Content
            className={cn("flex min-h-0 flex-1 flex-col", panel ? !bleed && "pb-(--safe-bottom)" : "gap-2")}
          >
            {shown}
          </DrawerPrimitive.Content>
        </DrawerPrimitive.Popup>
      </DrawerPrimitive.Viewport>
    </DrawerPrimitive.Portal>
  );
}

/** The handle at the top of every sheet from the window's foot (a panel's, the palette's on a phone); `slot` names it
 *  (`data-slot`), `className` places it. */
function SheetHandle({ slot = "sheet-handle", className }: { slot?: string; className?: string }) {
  return (
    <div
      aria-hidden="true"
      data-slot={slot}
      className={cn("mx-auto mt-2 mb-1 h-1 w-9 shrink-0 rounded-full bg-edge-hover", className)}
    />
  );
}

export {
  BottomSheet,
  BottomSheetContent,
  BottomSheetTitle,
  BottomSheetTrigger,
  SheetHandle,
  useSheetSide,
  type SheetSide,
};
