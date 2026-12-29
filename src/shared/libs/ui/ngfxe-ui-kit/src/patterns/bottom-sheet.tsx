// SPDX-License-Identifier: MPL-2.0
// The bottom sheet (Base UI's Drawer, MIT) for all that comes up from the window's foot: a panel a finger drags
// (`surface="panel"`, with its handle) and a menu's action sheet under a finger (`surface="actions"`). Modal, on the
// sheets' one surface (the popover's fill, the floating edge, the overlay's shadow, round top corners). It rises
// on the panels' spring, follows a drag, closes on a drag down or a flick and stops at `snapPoints`; one drawn already
// open (the page around it was drawn anew) stands there at once. A press outside belongs to the sheet
// (`../outsidePress.ts`) unless another overlay stands over it, or it is on a toast, which takes it. Named by `title`;
// an action sheet draws its own title (`BottomSheetTitle`).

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

import { useFrame } from "../frame";
import { usePortalContainer } from "../layout";
import { openOverlays, overlayRef } from "../overlay";
import { onToast, outsidePress } from "../outsidePress";
import { cn } from "../utils";
import { useTurnedDrag } from "./turnedDrag";

/** A detent: a share of the window's height (0 to 1), or pixels. */
type Detent = number;

/** The sheet's own surface, as its root knows it (a press outside asks it). */
const Surface = createContext<RefObject<HTMLDivElement | null> | null>(null);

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

/** The sheet: `open`/`onOpenChange` hold it from outside; `snapPoints`, its detents, the first where it
 *  opens (none: as tall as its content). */
function BottomSheet({
  open,
  onOpenChange,
  snapPoints,
  children,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  snapPoints?: readonly Detent[];
  children: ReactNode;
}) {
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
  useTurnedDrag(surface, open, turned, () => {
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
        swipeDirection="down"
        {...(snapPoints === undefined ? {} : { snapPoints: [...snapPoints], defaultSnapPoint: snapPoints[0] ?? null })}
      >
        <DrawnOpen value={drawnOpen}>{children}</DrawnOpen>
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

/** The sheet's surface: `title` (its accessible name) and `description` for assistive technology, `children` drawn.
 *  `surface`: a panel (its own surface and, unless told `handle={false}`, the handle a finger drags it by; `tall`, as tall as the window allows with the detents showing its
 *  top, else as tall as its content) or an action sheet (no surface: its content's cards, which draw its title). Focus
 *  on open and close: `initialFocus`, `finalFocus` (Base UI's). `slots`: its surface's and scrim's `data-slot` names,
 *  for tests and scenes. */
function BottomSheetContent({
  title,
  description,
  surface = "panel",
  tall = false,
  handle = true,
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
  const panel = surface === "panel";
  // on a turned page the drag is the kit's own (`./turnedDrag.ts`)
  const turned = useFrame().turn !== 0;
  // the overlays open: a panel is a drawer, an action sheet a menu (`../overlay.ts`)
  const ref = useMemo(() => overlayRef<HTMLDivElement>(panel ? "drawer" : "menu", own ?? undefined), [panel, own]);
  return (
    <DrawerPrimitive.Portal {...(container === null ? {} : { container })}>
      <DrawerPrimitive.Backdrop
        data-slot={slots?.scrim ?? "drawer-scrim"}
        className="fixed inset-0 z-(--z-overlay) bg-(--scrim) transition-opacity duration-(--dur-panel) ease-(--ease-out) data-[ending-style]:opacity-0 data-[starting-style]:opacity-0 data-[swiping]:duration-0"
      />
      <DrawerPrimitive.Viewport className="fixed inset-0 z-(--z-overlay) flex items-end justify-center">
        <DrawerPrimitive.Popup
          ref={ref}
          data-slot={slots?.surface ?? "drawer"}
          {...data}
          {...(turned ? { "data-base-ui-swipe-ignore": "" } : {})}
          {...(initialFocus === undefined ? {} : { initialFocus })}
          {...(finalFocus === undefined
            ? {}
            : {
                // a page's own say gives way to a window opened since, which has the keyboard (as `closeFocus`; the
                // sheet asks while it is still drawn)
                finalFocus: typeof finalFocus === "function" ? () => !ref.openedOver() && finalFocus() : finalFocus,
              })}
          className={cn(
            "relative flex w-full max-w-lg [transform:translateY(calc(var(--drawer-snap-point-offset)+var(--drawer-swipe-movement-y)+var(--page-drag,0px)))] flex-col transition-transform duration-(--dur-panel) ease-(--ease-spring) outline-none data-[ending-style]:[transform:translateY(100%)] data-[ending-style]:duration-(--dur-panel-out) data-[ending-style]:ease-(--ease-in) data-[starting-style]:[transform:translateY(100%)] data-[swiping]:duration-0 data-[swiping]:select-none phone:max-w-none",
            panel
              ? cn(
                  // clipped at its corners, never a scroller of its own: found text brought to the window's middle would
                  // move its head out of sight, and a finger could not bring it back
                  "min-w-0 overflow-clip rounded-t-xl border-x border-t border-edge bg-popover pr-(--safe-right) pl-(--safe-left) text-popover-foreground shadow-overlay",
                  // tall: at a detent below the window's height it stands lower by its offset and its content is that
                  // much shorter (the sheet's own offset, not inherited), so it ends at the window's foot
                  tall
                    ? "h-[calc(var(--view-h)-var(--safe-top)-1rem)] pb-(--drawer-snap-point-offset)"
                    : "max-h-[calc(var(--view-h)-var(--safe-top)-1rem)]",
                )
              : "mx-auto max-h-[calc(var(--view-h)-var(--safe-top)-2rem)] gap-2 px-2 pb-[max(var(--safe-bottom),0.5rem)]",
            drawnOpen && "transition-none",
            turned && "**:data-[slot=drawer-handle]:touch-none **:data-[slot=panel-header]:touch-none",
            className,
          )}
        >
          {panel ? (
            <>
              {handle ? <SheetHandle slot="drawer-handle" /> : null}
              <DrawerPrimitive.Title className="sr-only">{title}</DrawerPrimitive.Title>
            </>
          ) : null}
          {description === undefined ? null : (
            <DrawerPrimitive.Description className="sr-only">{description}</DrawerPrimitive.Description>
          )}
          <DrawerPrimitive.Content
            className={cn("flex min-h-0 flex-1 flex-col", panel ? "pb-(--safe-bottom)" : "gap-2")}
          >
            {children}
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

export { BottomSheet, BottomSheetContent, BottomSheetTitle, BottomSheetTrigger, SheetHandle };
