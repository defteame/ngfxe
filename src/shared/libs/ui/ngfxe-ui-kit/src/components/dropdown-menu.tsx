// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's DropdownMenu (MIT, new-york-v4) over Radix's: the menus under a pointer (`./menu.tsx`). A mouse opens a
// menu on press, as a desktop's menus do; a finger on a tap alone (`../fingerOpens.ts`: a finger that starts to scroll
// across a menu's title opens nothing). A press outside an open menu closes it and reaches nothing under it
// (`../outsidePress.ts`). Its rows, labels, ticks and shortcuts follow the menu spec (`./menu-row.ts`).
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

import * as DropdownMenuPrimitive from "@radix-ui/react-dropdown-menu";
import { CheckIcon } from "lucide-react";
import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type PointerEvent,
  type ReactNode,
  type RefObject,
} from "react";

import { useFingerOpens } from "../fingerOpens";
import { outsidePress } from "../outsidePress";
import { usePortalContainer } from "../layout";
import { useMenuGives } from "../opener-focus";
import { closeFocus, useOverlayRef } from "../overlay";
// what last moved the page, on its root (`data-input`): a row the pointer moved to shows no ring
import "../open-focus";
import { cn } from "../utils";
import {
  MENU_ITEM,
  MENU_ITEM_TONE,
  MENU_LABEL,
  MENU_SEPARATOR,
  MENU_SHORTCUT,
  MENU_SURFACE,
  MENU_TICK,
} from "./menu-row";

/** The menu's open state and its change (a finger's tap on its title); `outside`, whether it closed for a press outside
 *  it (the focus left where the person pressed, not given back to its title). */
const Open = createContext<{ open: boolean; change: (open: boolean) => void; outside: RefObject<boolean> }>({
  open: false,
  change: () => undefined,
  outside: { current: false },
});

/** Radix's root, its open state kept here (or the caller's, where it passes `open`) so a finger's tap can open it. Not
 *  modal: Radix's modal menu hides the page from assistive technology while its controls can still be focused (axe's
 *  aria-hidden-focus), and the press outside is the kit's own (below). */
function DropdownMenu({
  open: given,
  defaultOpen = false,
  modal = false,
  ...props
}: ComponentProps<typeof DropdownMenuPrimitive.Root>) {
  const [own, setOwn] = useState(defaultOpen);
  const open = given ?? own;
  const outside = useRef(false);
  const change = (o: boolean) => {
    if (given === undefined) setOwn(o);
    props.onOpenChange?.(o);
  };
  // while it is open, a press outside it is its own: it closes the menu, and nothing under the menu sees it
  const latest = useRef(change);
  useEffect(() => {
    latest.current = change;
  });
  useEffect(
    () =>
      open
        ? outsidePress(() => {
            outside.current = true;
            latest.current(false);
          })
        : undefined,
    [open],
  );
  return (
    <Open value={{ open, change, outside }}>
      <DropdownMenuPrimitive.Root {...props} modal={modal} open={open} onOpenChange={change} />
    </Open>
  );
}

/** A menu's title: Radix's, but a finger opens it at its tap, not its touch. */
function DropdownMenuTrigger({
  onPointerDown,
  onPointerEnter,
  onPointerMove,
  onPointerUp,
  onPointerCancel,
  onClick,
  ...props
}: ComponentProps<typeof DropdownMenuPrimitive.Trigger>) {
  const { open, change } = useContext(Open);
  const fingers = useFingerOpens(open, change, {
    onPointerDown,
    onPointerEnter,
    onPointerMove,
    onPointerUp,
    onPointerCancel,
    onClick,
  });
  return <DropdownMenuPrimitive.Trigger {...props} {...fingers} />;
}
const DropdownMenuRadioGroup = DropdownMenuPrimitive.RadioGroup;

/** A closing menu's focus back on its title (`title`) after a choice, Escape or a row gone grey as it closed, by the
 *  kit: not modal, Radix's own return gives up after any focus outside, and a disabled row drops the focus to the page.
 *  Not where an overlay a row opened keeps the keyboard or the page chose (`e` prevented), nor after a press outside
 *  (`outside`, reset here): the focus left where the person pressed; nor where a row's choice put the focus on a
 *  control of the page itself (a field it opened). Only a focus left nowhere comes back: on the page, on a row gone, or
 *  on what holds the title (a dialog around the menu takes it as its row goes). */
function backToTitle(e: Event, outside: RefObject<boolean>, title: HTMLElement | null): void {
  const away = outside.current;
  outside.current = false;
  if (e.defaultPrevented) return;
  e.preventDefault();
  if (away || title?.isConnected !== true) return;
  const at = document.activeElement;
  if (at === null || at === document.body || !at.isConnected || at.contains(title))
    title.focus({ preventScroll: true });
}

/** A menu dropped from its trigger: as wide as its widest row (up to 20rem or the room beside the trigger), 8 px from
 *  the window's edges, as tall as the room there, scrolling beyond it. As it closes the focus goes back to its title
 *  (a choice by key or pointer, Escape), unless a press outside closed it or an overlay a row opened holds the focus;
 *  under a pointer the title shows no ring for it (`../styles.css`). */
function DropdownMenuContent({
  className,
  sideOffset = 6,
  collisionPadding = 8,
  onCloseAutoFocus,
  ref,
  ...props
}: ComponentProps<typeof DropdownMenuPrimitive.Content>) {
  const container = usePortalContainer();
  const own = useOverlayRef("menu", ref);
  const { outside } = useContext(Open);
  // the menu's title by its id, as its content names it (Radix's `aria-labelledby`), kept from its drawing to its
  // close and found then: a title drawn again meanwhile (its column moved) is still found
  const title = useRef<string | null>(null);
  const gives = useMenuGives(onCloseAutoFocus);
  const mine = useMemo(
    () => (el: HTMLDivElement | null) => {
      if (el !== null) title.current = el.getAttribute("aria-labelledby");
      gives(el);
      return own(el);
    },
    [own, gives],
  );
  return (
    <DropdownMenuPrimitive.Portal container={container}>
      <DropdownMenuPrimitive.Content
        data-slot="dropdown-menu-content"
        sideOffset={sideOffset}
        collisionPadding={collisionPadding}
        className={cn(
          MENU_SURFACE,
          "data-[side=bottom]:slide-in-from-top-0.5 data-[side=top]:slide-in-from-bottom-0.5 data-[side=right]:slide-in-from-left-0.5 data-[side=left]:slide-in-from-right-0.5 max-h-(--radix-dropdown-menu-content-available-height) max-w-[min(20rem,var(--radix-dropdown-menu-content-available-width))] origin-(--radix-dropdown-menu-content-transform-origin) data-[state=closed]:animate-out data-[state=closed]:duration-(--dur-fast) data-[state=closed]:ease-in data-[state=closed]:fade-out-0 data-[state=open]:animate-in data-[state=open]:duration-(--dur) data-[state=open]:ease-out data-[state=open]:fade-in-0 data-[state=open]:zoom-in-98",
          className,
        )}
        {...props}
        onCloseAutoFocus={(e) => {
          closeFocus(e, own, onCloseAutoFocus);
          backToTitle(e, outside, title.current === null ? null : document.getElementById(title.current));
        }}
        ref={mine}
      />
    </DropdownMenuPrimitive.Portal>
  );
}

/** A row of a closing menu moves no focus. Radix focuses the menu as the pointer leaves a row, and a row as the pointer
 *  moves over it; while the menu fades out, that would take the keyboard from what the row's command opened (a dialog's
 *  field), with nothing to give it back now the menu is not modal. */
function stillWhileClosing(theirs?: (e: PointerEvent<HTMLDivElement>) => void) {
  return (e: PointerEvent<HTMLDivElement>) => {
    theirs?.(e);
    if (e.currentTarget.closest('[role="menu"]')?.getAttribute("data-state") === "closed") e.preventDefault();
  };
}

function DropdownMenuItem({
  className,
  variant = "default",
  onPointerLeave,
  onPointerMove,
  ...props
}: ComponentProps<typeof DropdownMenuPrimitive.Item> & { variant?: "default" | "destructive" }) {
  return (
    <DropdownMenuPrimitive.Item
      data-slot="dropdown-menu-item"
      data-variant={variant}
      className={cn(MENU_ITEM, MENU_ITEM_TONE[variant], className)}
      onPointerLeave={stillWhileClosing(onPointerLeave)}
      onPointerMove={stillWhileClosing(onPointerMove)}
      {...props}
    />
  );
}

/** The tick a chosen row shows at its end; its room kept on every row that can be chosen, so their shortcuts line up. */
function Tick() {
  return (
    <DropdownMenuPrimitive.ItemIndicator forceMount className={MENU_TICK}>
      <CheckIcon aria-hidden="true" className="size-icon-xs text-primary" />
    </DropdownMenuPrimitive.ItemIndicator>
  );
}

function DropdownMenuRadioItem({
  className,
  children,
  onPointerLeave,
  onPointerMove,
  ...props
}: ComponentProps<typeof DropdownMenuPrimitive.RadioItem>) {
  return (
    <DropdownMenuPrimitive.RadioItem
      data-slot="dropdown-menu-radio-item"
      className={cn(MENU_ITEM, MENU_ITEM_TONE.default, className)}
      onPointerLeave={stillWhileClosing(onPointerLeave)}
      onPointerMove={stillWhileClosing(onPointerMove)}
      {...props}
    >
      {children}
      <Tick />
    </DropdownMenuPrimitive.RadioItem>
  );
}

function DropdownMenuCheckboxItem({
  className,
  children,
  onPointerLeave,
  onPointerMove,
  ...props
}: ComponentProps<typeof DropdownMenuPrimitive.CheckboxItem>) {
  return (
    <DropdownMenuPrimitive.CheckboxItem
      data-slot="dropdown-menu-checkbox-item"
      className={cn(MENU_ITEM, MENU_ITEM_TONE.default, className)}
      onPointerLeave={stillWhileClosing(onPointerLeave)}
      onPointerMove={stillWhileClosing(onPointerMove)}
      {...props}
    >
      {children}
      <Tick />
    </DropdownMenuPrimitive.CheckboxItem>
  );
}

function DropdownMenuLabel({ className, ...props }: ComponentProps<typeof DropdownMenuPrimitive.Label>) {
  return (
    <DropdownMenuPrimitive.Label data-slot="dropdown-menu-label" className={cn(MENU_LABEL, className)} {...props} />
  );
}

function DropdownMenuSeparator({ className, ...props }: ComponentProps<typeof DropdownMenuPrimitive.Separator>) {
  return (
    <DropdownMenuPrimitive.Separator
      data-slot="dropdown-menu-separator"
      className={cn(MENU_SEPARATOR, className)}
      {...props}
    />
  );
}

/** A row's shortcut at its end (`./menu-row.ts`: muted, gone under a finger). */
function DropdownMenuShortcut({ className, ...props }: ComponentProps<"span">) {
  return <span data-slot="dropdown-menu-shortcut" className={cn(MENU_SHORTCUT, className)} {...props} />;
}

/** A row of two lines: its title on one line, `note` (what it does, why it is off) wrapping under it. */
function MenuItemText({ title, note }: { title: ReactNode; note?: ReactNode }) {
  return note === undefined || note === null || note === "" ? (
    <span className="min-w-0 flex-1">{title}</span>
  ) : (
    <span className="flex min-w-0 flex-1 flex-col gap-0.5">
      <span className="whitespace-nowrap">{title}</span>
      <span data-slot="menu-item-note" className="text-note text-muted-foreground">
        {note}
      </span>
    </span>
  );
}

export {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
  MenuItemText,
};
