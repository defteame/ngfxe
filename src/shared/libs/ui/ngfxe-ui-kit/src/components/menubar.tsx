// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Menubar (MIT, new-york-v4) over Radix's: the running phone's menus (Phone, Emulator, View, Help), flat in
// the top bar; arrow keys move through it, Escape closes it. A mouse opens a menu on press, and another on entering its
// title while one is open, as a desktop's menu bar does; a finger opens one on a tap alone (`../fingerOpens.ts`). A
// press outside the open menu and the titles closes it and reaches nothing under it (`../outsidePress.ts`). Menus fade
// in, and out a little faster; a title pressed while one fades out opens and keeps its menu (`MenubarContent`). Rows,
// labels, ticks and shortcuts follow the menu spec (`./menu-row.ts`).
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

import * as MenubarPrimitive from "@radix-ui/react-menubar";
import { CheckIcon, ChevronRightIcon } from "lucide-react";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
} from "react";

import { useFingerOpens } from "../fingerOpens";
import { outsidePress } from "../outsidePress";
import { useMenuGives } from "../opener-focus";
import { closeFocus, useOverlayRef } from "../overlay";
// what last moved the page, on its root (`data-input`): a row the pointer moved to shows no ring
import "../open-focus";
import { cn } from "../utils";
import { interactive } from "./interactive";
import {
  MENU_ITEM,
  MENU_ITEM_TONE,
  MENU_LABEL,
  MENU_SEPARATOR,
  MENU_SHORTCUT,
  MENU_SURFACE,
  MENU_TICK,
} from "./menu-row";

/** The bar's open menu (its value; "" for none) and its change; the title press that opened it, kept (`opens`) and
 *  checked (`opened`: whether an event is that press). */
interface BarState {
  value: string;
  change: (value: string) => void;
  opens: (press: Event | null) => void;
  opened: (e: Event) => boolean;
}
const Open = createContext<BarState>({
  value: "",
  change: () => undefined,
  opens: () => undefined,
  opened: () => false,
});
/** The menu a title opens. */
const MenuValue = createContext("");

/** One menu of the bar: its value its own (the caller's, else one made here), so its title's tap can name it. */
function MenubarMenu({ value: given, ...props }: ComponentProps<typeof MenubarPrimitive.Menu>) {
  const made = useId();
  const value = given ?? made;
  return (
    <MenuValue value={value}>
      <MenubarPrimitive.Menu value={value} {...props} />
    </MenuValue>
  );
}

const MenubarRadioGroup = MenubarPrimitive.RadioGroup;
const MenubarSub = MenubarPrimitive.Sub;

/** Radix's bar, the menu open kept here (or the caller's, where it passes `value`) so a finger's tap can open one. */
function Menubar({
  className,
  value: given,
  defaultValue = "",
  onValueChange,
  ...props
}: ComponentProps<typeof MenubarPrimitive.Root>) {
  const [own, setOwn] = useState(defaultValue);
  const value = given ?? own;
  const change = useCallback(
    (v: string) => {
      if (given === undefined) setOwn(v);
      onValueChange?.(v);
    },
    [given, onValueChange],
  );
  const opening = useRef<Event | null>(null);
  const state = useMemo(
    () => ({
      value,
      change,
      opens: (press: Event | null) => {
        opening.current = press;
      },
      opened: (e: Event) => e === opening.current,
    }),
    [value, change],
  );
  // while a menu is open, a press outside it and the bar's titles is its own: it closes, and nothing under it sees it
  const latest = useRef(change);
  useEffect(() => {
    latest.current = change;
  });
  useEffect(
    () =>
      value === ""
        ? undefined
        : outsidePress(
            () => {
              latest.current("");
            },
            (el) => el.closest('[data-slot="menubar-trigger"]') !== null,
          ),
    [value],
  );
  return (
    <Open value={state}>
      <MenubarPrimitive.Root
        data-slot="menubar"
        className={cn("flex items-center gap-0.5", className)}
        value={value}
        onValueChange={change}
        {...props}
      />
    </Open>
  );
}

/** A menu's title: Radix's, but a finger opens its menu at its tap, not its touch. `tight`: at every width as near to its
 *  neighbours as on a phone's window, for a bar with little room. */
function MenubarTrigger({
  className,
  tight = false,
  onPointerDown,
  onPointerEnter,
  onPointerMove,
  onPointerUp,
  onPointerCancel,
  onClick,
  ...props
}: ComponentProps<typeof MenubarPrimitive.Trigger> & { tight?: boolean }) {
  const bar = useContext(Open);
  const value = useContext(MenuValue);
  const fingers = useFingerOpens(
    bar.value === value,
    (o) => {
      bar.change(o ? value : "");
    },
    {
      onPointerDown(e) {
        // a press that opens this title's menu, which no other menu's layer may take for a press outside it
        bar.opens(bar.value === value ? null : e.nativeEvent);
        onPointerDown?.(e);
      },
      onPointerEnter,
      onPointerMove,
      onPointerUp,
      onPointerCancel,
      onClick,
    },
  );
  return (
    <MenubarPrimitive.Trigger
      data-slot="menubar-trigger"
      className={cn(
        interactive({ focus: "outside", fill: "quiet", icon: "none", dim: false }),
        "relative flex h-control-sm items-center rounded-md px-2 text-body font-control text-foreground transition-colors select-none after:absolute after:-inset-(--spacing-hit) hover:text-foreground data-[state=open]:bg-hover data-[state=open]:text-foreground",
        !tight && "sm:px-3",
        className,
      )}
      {...props}
      {...fingers}
    />
  );
}

/** A menu, fading in and out. While it fades out it is still a layer, so a title pressed then opens and keeps its menu:
 *  the press belongs to that title, not to an outside press that would close the bar's menu again
 *  (`onInteractOutside`), and this menu's late close focus gives way to a menu opened since (`../overlay.ts`'s
 *  `closeFocus`). Without that, pressing *Emulator* again just after choosing in it shows the menu and loses it. The
 *  same for submenus. Each is as wide as its widest row (up to 20rem or the room beside its trigger), 8 px from the
 *  window's edges, as tall as the room there, scrolling beyond it. */
function MenubarContent({
  className,
  align = "start",
  sideOffset = 6,
  collisionPadding = 8,
  onInteractOutside,
  onCloseAutoFocus,
  ref,
  ...props
}: ComponentProps<typeof MenubarPrimitive.Content>) {
  const own = useOverlayRef("menu", ref);
  const bar = useContext(Open);
  const mine = useContext(MenuValue);
  const gives = useMenuGives(onCloseAutoFocus);
  const drawn = useMemo(
    () => (el: HTMLDivElement | null) => {
      gives(el);
      return own(el);
    },
    [own, gives],
  );
  return (
    <MenubarPrimitive.Portal>
      <MenubarPrimitive.Content
        data-slot="menubar-content"
        align={align}
        sideOffset={sideOffset}
        collisionPadding={collisionPadding}
        className={cn(
          MENU_SURFACE,
          "max-h-(--radix-menubar-content-available-height) max-w-[min(20rem,var(--radix-menubar-content-available-width))] origin-(--radix-menubar-content-transform-origin) data-[state=closed]:animate-out data-[state=closed]:duration-(--dur-fast) data-[state=closed]:ease-(--ease-in) data-[state=closed]:fade-out-0 data-[state=open]:animate-in data-[state=open]:duration-(--dur) data-[state=open]:ease-(--ease-out) data-[state=open]:fade-in-0",
          className,
        )}
        {...props}
        onInteractOutside={(e) => {
          // a menu on its way out closes nothing more, and a title press that opens a menu belongs to that menu:
          // neither counts as outside this one
          if (bar.value !== mine || bar.opened(e.detail.originalEvent)) {
            e.preventDefault();
            return;
          }
          onInteractOutside?.(e);
        }}
        onCloseAutoFocus={(e) => {
          closeFocus(e, own, onCloseAutoFocus);
        }}
        ref={drawn}
      />
    </MenubarPrimitive.Portal>
  );
}

/** A submenu's item (the firmware studio's *Open recent*, *Dies*): its words (and what is in force at their end),
 *  then its chevron. */
function MenubarSubTrigger({ className, children, ...props }: ComponentProps<typeof MenubarPrimitive.SubTrigger>) {
  return (
    <MenubarPrimitive.SubTrigger
      data-slot="menubar-sub-trigger"
      className={cn(MENU_ITEM, MENU_ITEM_TONE.default, "data-[state=open]:bg-hover", className)}
      {...props}
    >
      <span className="flex min-w-0 flex-1 items-center gap-2">{children}</span>
      <ChevronRightIcon className="size-icon-xs" />
    </MenubarPrimitive.SubTrigger>
  );
}

function MenubarSubContent({
  className,
  collisionPadding = 8,
  ref,
  ...props
}: ComponentProps<typeof MenubarPrimitive.SubContent>) {
  const own = useOverlayRef("menu", ref);
  return (
    <MenubarPrimitive.Portal>
      <MenubarPrimitive.SubContent
        data-slot="menubar-sub-content"
        collisionPadding={collisionPadding}
        className={cn(
          MENU_SURFACE,
          "max-h-(--radix-menubar-content-available-height) max-w-[min(20rem,var(--radix-menubar-content-available-width))] data-[state=closed]:animate-out data-[state=closed]:duration-(--dur-fast) data-[state=closed]:ease-(--ease-in) data-[state=closed]:fade-out-0 data-[state=open]:animate-in data-[state=open]:duration-(--dur) data-[state=open]:ease-(--ease-out) data-[state=open]:fade-in-0",
          className,
        )}
        {...props}
        ref={own}
      />
    </MenubarPrimitive.Portal>
  );
}

function MenubarItem({
  className,
  variant = "default",
  ...props
}: ComponentProps<typeof MenubarPrimitive.Item> & { variant?: "default" | "destructive" }) {
  return (
    <MenubarPrimitive.Item
      data-slot="menubar-item"
      data-variant={variant}
      className={cn(MENU_ITEM, MENU_ITEM_TONE[variant], className)}
      {...props}
    />
  );
}

/** The tick a chosen row shows at its end; its room kept on every row that can be chosen, so their shortcuts line up. */
function Tick() {
  return (
    <MenubarPrimitive.ItemIndicator forceMount className={MENU_TICK}>
      <CheckIcon aria-hidden="true" className="size-icon-xs text-primary" />
    </MenubarPrimitive.ItemIndicator>
  );
}

function MenubarCheckboxItem({ className, children, ...props }: ComponentProps<typeof MenubarPrimitive.CheckboxItem>) {
  return (
    <MenubarPrimitive.CheckboxItem
      data-slot="menubar-checkbox-item"
      className={cn(MENU_ITEM, MENU_ITEM_TONE.default, className)}
      {...props}
    >
      {children}
      <Tick />
    </MenubarPrimitive.CheckboxItem>
  );
}

function MenubarRadioItem({ className, children, ...props }: ComponentProps<typeof MenubarPrimitive.RadioItem>) {
  return (
    <MenubarPrimitive.RadioItem
      data-slot="menubar-radio-item"
      className={cn(MENU_ITEM, MENU_ITEM_TONE.default, className)}
      {...props}
    >
      {children}
      <Tick />
    </MenubarPrimitive.RadioItem>
  );
}

function MenubarLabel({ className, ...props }: ComponentProps<typeof MenubarPrimitive.Label>) {
  return <MenubarPrimitive.Label data-slot="menubar-label" className={cn(MENU_LABEL, className)} {...props} />;
}

function MenubarSeparator({ className, ...props }: ComponentProps<typeof MenubarPrimitive.Separator>) {
  return (
    <MenubarPrimitive.Separator data-slot="menubar-separator" className={cn(MENU_SEPARATOR, className)} {...props} />
  );
}

/** A row's shortcut at its end (`./menu-row.ts`: muted, gone under a finger). */
function MenubarShortcut({ className, ...props }: ComponentProps<"span">) {
  return <span data-slot="menubar-shortcut" className={cn(MENU_SHORTCUT, className)} {...props} />;
}

export {
  Menubar,
  MenubarCheckboxItem,
  MenubarContent,
  MenubarItem,
  MenubarLabel,
  MenubarMenu,
  MenubarRadioGroup,
  MenubarRadioItem,
  MenubarSeparator,
  MenubarShortcut,
  MenubarSub,
  MenubarSubContent,
  MenubarSubTrigger,
  MenubarTrigger,
};
