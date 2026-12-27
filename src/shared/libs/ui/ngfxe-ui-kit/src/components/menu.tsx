// SPDX-License-Identifier: MPL-2.0
// A menu of actions, one API on every device (`docs/architecture/ui.md`): a dropdown under its trigger where a pointer
// hovers and on a large touch screen (`../layout.ts`'s `usePresentation`: anchored at its trigger, its rows a finger's
// target), or an action sheet from the bottom on a phone-shaped window and under a finger on a window under 1024 px
// (its title, 44 px rows, a separate Cancel row) on the kit's bottom sheet (`../patterns/bottom-sheet.tsx`); the
// sheet's arrows move as the dropdown's. The presentation is chosen when it opens and kept until it closes; the items are
// written once for both. The dropdown's rows follow the menu spec (`./menu-row.ts`); the sheet has its own: its title
// over a line, a hairline between rows, groups set apart by a line with room round it.

import * as DropdownMenuPrimitive from "@radix-ui/react-dropdown-menu";
import { CheckIcon } from "lucide-react";
import {
  createContext,
  useContext,
  useId,
  useState,
  type ComponentProps,
  type KeyboardEvent,
  type ReactElement,
  type ReactNode,
} from "react";

import { usePresentation } from "../layout";
import { useMenuGives } from "../opener-focus";
import { BottomSheet, BottomSheetContent, BottomSheetTitle, BottomSheetTrigger } from "../patterns/bottom-sheet";
import { cn } from "../utils";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  MenuItemText,
} from "./dropdown-menu";
import { interactive } from "./interactive";
import { MENU_SHORTCUT } from "./menu-row";

type As = "popover" | "sheet";

/** A row's own marks (`data-*`), for a page's tests and scenes to find it by: drawn on the row in either form. */
type DataProps = Record<`data-${string}`, string | undefined>;

/** The `data-*` marks among a row's props. */
function dataOf(props: object): DataProps {
  return Object.fromEntries(Object.entries(props).filter(([k]) => k.startsWith("data-")));
}

const Ctx = createContext<{ as: As; close: () => void }>({ as: "popover", close: () => undefined });

/** The menu: `open`/`onOpenChange` to hold it from outside, else it holds itself. */
function Menu({
  children,
  open: given,
  onOpenChange,
}: {
  children: ReactNode;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
}) {
  const [own, setOwn] = useState(false);
  const open = given ?? own;
  const as = usePresentation(open);
  const set = (o: boolean) => {
    setOwn(o);
    onOpenChange?.(o);
  };
  const value = {
    as,
    close: () => {
      set(false);
    },
  };
  return (
    <Ctx.Provider value={value}>
      {as === "popover" ? (
        <DropdownMenu open={open} onOpenChange={set}>
          {children}
        </DropdownMenu>
      ) : (
        <BottomSheet open={open} onOpenChange={set}>
          {children}
        </BottomSheet>
      )}
    </Ctx.Provider>
  );
}

/** What opens the menu (its child, `asChild`); what a wrapper gives it (a tooltip's trigger) passed on to that child. */
function MenuTrigger({ children, ...props }: { children: ReactNode } & Omit<ComponentProps<"button">, "children">) {
  const { as } = useContext(Ctx);
  return as === "popover" ? (
    <DropdownMenuPrimitive.Trigger asChild {...props}>
      {children}
    </DropdownMenuPrimitive.Trigger>
  ) : (
    <BottomSheetTrigger {...props}>{children as ReactElement}</BottomSheetTrigger>
  );
}

/** An action sheet's keys, as a dropdown's: the arrows move the focus to the next or the last item that can act (round
 *  from either end), Home and End to the first and the last; Tab passes as ever. */
function moveAmongItems(e: KeyboardEvent<HTMLElement>): void {
  const items = [...e.currentTarget.querySelectorAll<HTMLElement>('[role^="menuitem"]:not(:disabled)')];
  if (items.length === 0) return;
  const at = items.findIndex((el) => el === document.activeElement);
  const to =
    e.key === "ArrowDown"
      ? (at + 1) % items.length
      : e.key === "ArrowUp"
        ? (at <= 0 ? items.length : at) - 1
        : e.key === "Home"
          ? 0
          : e.key === "End"
            ? items.length - 1
            : null;
  if (to === null) return;
  e.preventDefault();
  items[to]?.focus();
}

/** The menu's items; `title` names it (the sheet's heading, the dropdown's accessible name). */
function MenuContent({
  title,
  children,
  align = "end",
  side,
  sideOffset,
  className,
  onCloseAutoFocus,
}: {
  title: string;
  children: ReactNode;
  align?: "start" | "center" | "end";
  /** Where a dropdown opens beside its trigger (a sheet is the window's foot's). Above or below, it keeps its side and
   *  scrolls where the window is too short for it; beside (`left`, `right`: a row's menu in a tall list) it slides up or
   *  down to stand whole in the window, 8 px from its edges, wherever the window can hold it. */
  side?: "top" | "bottom" | "left" | "right";
  /** How far a dropdown stands from its trigger, CSS px (a bar's menus: just below the bar's edge). */
  sideOffset?: number;
  className?: string;
  /** Where the keyboard's focus goes as it closes (Radix's: `preventDefault` keeps it from the trigger). */
  onCloseAutoFocus?: (e: Event) => void;
}) {
  const { as, close } = useContext(Ctx);
  const gives = useMenuGives(onCloseAutoFocus);
  if (as === "popover")
    return (
      <DropdownMenuContent
        align={align}
        {...(side === undefined ? {} : { side })}
        {...(sideOffset === undefined ? {} : { sideOffset })}
        collisionPadding={8}
        aria-label={title}
        className={className}
        {...(onCloseAutoFocus === undefined ? {} : { onCloseAutoFocus })}
      >
        {children}
      </DropdownMenuContent>
    );
  return (
    <BottomSheetContent
      title={title}
      surface="actions"
      slots={{ surface: "menu-sheet", scrim: "menu-sheet-overlay" }}
      // where the keyboard's focus goes as it closes: back to its trigger unless the page's own says otherwise
      {...(onCloseAutoFocus === undefined
        ? {}
        : {
            finalFocus: () => {
              const e = new Event("closeAutoFocus", { cancelable: true });
              onCloseAutoFocus(e);
              return !e.defaultPrevented;
            },
          })}
    >
      <div className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-edge bg-popover text-popover-foreground shadow-overlay">
        <BottomSheetTitle className="border-b px-4 pt-3 pb-2 text-center font-heading text-note font-semibold text-muted-foreground">
          {title}
        </BottomSheetTitle>
        {/* in a short window the list scrolls, its edges fading where it hides more (a row cut there reads as more) */}
        <div
          ref={gives}
          role="menu"
          aria-label={title}
          className="flex min-h-0 scroll-fade flex-col overflow-y-auto overscroll-contain"
          onKeyDown={moveAmongItems}
        >
          {children}
        </div>
      </div>
      {/* a long list scrolls; Cancel keeps its height */}
      <button
        type="button"
        data-slot="menu-sheet-cancel"
        onClick={close}
        className={cn(
          interactive({ focus: "outside", fill: "quiet", icon: "none", dim: false }),
          "flex h-control w-full shrink-0 items-center justify-center rounded-xl border border-edge bg-popover text-body font-control text-foreground shadow-overlay transition-colors duration-(--dur-fast)",
        )}
      >
        Cancel
      </button>
    </BottomSheetContent>
  );
}

/** An action sheet row: 44 px under a finger, a hairline above it unless it follows the title, a label or a separator;
 *  a two-line row keeps its icon on its title's line; the last row's corners the sheet's, so its ring inside follows
 *  them, never cut by the sheet's round end. */
const SHEET_ROW =
  "flex min-h-control w-full shrink-0 items-center gap-3 px-4 py-2 text-left text-body disabled:dim-off in-data-[input=pointer]:focus-visible:outline-none not-disabled:hover:overlay-hover pressed:overlay-pressed has-[[data-slot=menu-item-note]]:items-start [[data-slot=menu-sheet-item]+&]:hairline-t last:rounded-b-xl [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-icon has-[[data-slot=menu-item-note]]:[&>svg]:mt-[calc((var(--text-body--line-height)-var(--spacing-icon))/2)]";

/** An action: `onSelect` runs it (and the menu closes); `variant="destructive"` for one that loses something. */
function MenuItem({
  onSelect,
  disabled = false,
  variant = "default",
  item,
  children,
  className,
  ...props
}: {
  onSelect?: () => void;
  disabled?: boolean;
  variant?: "default" | "destructive";
  /** What it is, for a page's own tests and scenes to find it by (`data-item`). */
  item?: string;
  children: ReactNode;
  className?: string;
} & Omit<ComponentProps<"button">, "onSelect" | "children" | "className" | "disabled">) {
  const { as, close } = useContext(Ctx);
  if (as === "popover")
    return (
      <DropdownMenuItem
        variant={variant}
        disabled={disabled}
        data-item={item}
        {...dataOf(props)}
        {...(onSelect ? { onSelect } : {})}
        {...(className === undefined ? {} : { className })}
      >
        {children}
      </DropdownMenuItem>
    );
  return (
    <button
      type="button"
      role="menuitem"
      data-slot="menu-sheet-item"
      data-variant={variant}
      data-item={item}
      disabled={disabled}
      onClick={() => {
        close();
        onSelect?.();
      }}
      className={cn(
        SHEET_ROW,
        variant === "destructive"
          ? "text-destructive [&_svg]:text-destructive"
          : "text-foreground [&_svg:not([class*='text-'])]:text-muted-foreground",
        className,
      )}
      {...props}
    >
      {children}
    </button>
  );
}

/** A choice of one: the one in force (`value`) and its change. */
const Choice = createContext<{ value: string; onValueChange: (value: string) => void }>({
  value: "",
  onValueChange: () => undefined,
});

/** A row's tick in the sheet: at its end, in the one blue, where it is on. */
function Tick({ on }: { on: boolean }) {
  return on ? <CheckIcon aria-hidden="true" className="ml-auto text-primary" /> : null;
}

/** A tick (`checked`), turned by `onSelect`, which closes the menu; `note`, a line under its words saying what it does
 *  (its description, not its name). */
function MenuCheckboxItem({
  checked,
  onSelect,
  disabled = false,
  item,
  note,
  children,
  ...props
}: {
  checked: boolean;
  onSelect: () => void;
  disabled?: boolean;
  /** What it is (`data-item`). */
  item?: string;
  note?: string;
  children: ReactNode;
} & DataProps) {
  const { as, close } = useContext(Ctx);
  const id = useId();
  const data = dataOf(props);
  const words =
    note === undefined ? (
      children
    ) : (
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span id={`${id}-title`} className="whitespace-nowrap">
          {children}
        </span>
        <span id={`${id}-note`} data-slot="menu-item-note" className="text-note text-muted-foreground">
          {note}
        </span>
      </span>
    );
  const named = note === undefined ? {} : { "aria-labelledby": `${id}-title`, "aria-describedby": `${id}-note` };
  if (as === "popover")
    return (
      <DropdownMenuCheckboxItem
        checked={checked}
        disabled={disabled}
        onSelect={onSelect}
        data-item={item}
        {...data}
        {...named}
      >
        {words}
      </DropdownMenuCheckboxItem>
    );
  return (
    <button
      type="button"
      role="menuitemcheckbox"
      aria-checked={checked}
      data-slot="menu-sheet-item"
      data-item={item}
      disabled={disabled}
      onClick={() => {
        close();
        onSelect();
      }}
      className={cn(SHEET_ROW, "text-foreground [&_svg:not([class*='text-'])]:text-muted-foreground")}
      {...data}
      {...named}
    >
      {words}
      <Tick on={checked} />
    </button>
  );
}

/** A choice of one among its items (`MenuRadioItem`): `value` the one in force, `onValueChange` a choice made. */
function MenuRadioGroup({
  value,
  onValueChange,
  children,
}: {
  value: string;
  onValueChange: (value: string) => void;
  children: ReactNode;
}) {
  const { as } = useContext(Ctx);
  return (
    <Choice.Provider value={{ value, onValueChange }}>
      {as === "popover" ? (
        <DropdownMenuRadioGroup value={value} onValueChange={onValueChange}>
          {children}
        </DropdownMenuRadioGroup>
      ) : (
        <div role="group" className="contents">
          {children}
        </div>
      )}
    </Choice.Provider>
  );
}

/** One of a choice (`value`): chosen, the menu closes. */
function MenuRadioItem({
  value,
  disabled = false,
  children,
  ...props
}: {
  value: string;
  disabled?: boolean;
  children: ReactNode;
} & DataProps) {
  const { as, close } = useContext(Ctx);
  const choice = useContext(Choice);
  const data = dataOf(props);
  if (as === "popover")
    return (
      <DropdownMenuRadioItem value={value} disabled={disabled} data-item={value} {...data}>
        {children}
      </DropdownMenuRadioItem>
    );
  const on = choice.value === value;
  return (
    <button
      type="button"
      role="menuitemradio"
      aria-checked={on}
      data-slot="menu-sheet-item"
      data-item={value}
      {...data}
      disabled={disabled}
      onClick={() => {
        close();
        choice.onValueChange(value);
      }}
      className={cn(SHEET_ROW, "text-foreground [&_svg:not([class*='text-'])]:text-muted-foreground")}
    >
      {children}
      <Tick on={on} />
    </button>
  );
}

/** A divider between groups of items: in the sheet a line across it with room above and below. */
function MenuSeparator() {
  const { as } = useContext(Ctx);
  return as === "popover" ? (
    <DropdownMenuSeparator />
  ) : (
    // a group set apart by a band of the quiet tint (8 px), never one more hairline among the rows' lines
    <div role="separator" data-slot="menu-sheet-separator" className="h-2 shrink-0 bg-tint" />
  );
}

/** An item's shortcut at its end: muted, gone under a finger. */
function MenuShortcut({ children }: { children: ReactNode }) {
  return (
    <span data-slot="menu-shortcut" className={MENU_SHORTCUT}>
      {children}
    </span>
  );
}

/** A group's heading. */
function MenuLabel({ children }: { children: ReactNode }) {
  const { as } = useContext(Ctx);
  return as === "popover" ? (
    <DropdownMenuLabel>{children}</DropdownMenuLabel>
  ) : (
    <div data-slot="menu-sheet-label" className="px-4 pt-3 pb-1 section-label">
      {children}
    </div>
  );
}

export {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuItem,
  MenuLabel,
  MenuRadioGroup,
  MenuItemText,
  MenuRadioItem,
  MenuSeparator,
  MenuShortcut,
  MenuTrigger,
};
