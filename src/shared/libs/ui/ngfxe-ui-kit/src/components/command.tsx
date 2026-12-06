// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Command (MIT, new-york-v4) over cmdk (MIT): the command palette, a filter field and groups of commands in
// a dialog, each row a target tall with its shortcut chip (none under a finger). The field spans the dialog with its
// search icon inside and a line under it at a field's contrast (`--input`). On a phone-shaped window the dialog is a
// sheet at the foot, edge to edge under its handle, its field ending in a Close button. Closed, it gives the keyboard
// back to the control that had it (`../opener-focus.ts`).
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

import { Command as CommandPrimitive } from "cmdk";
import { SearchIcon, XIcon } from "lucide-react";
import { createContext, useContext, type ComponentProps, type ReactNode } from "react";

import { useOpenerFocus } from "../opener-focus";
import { SheetHandle } from "../patterns/bottom-sheet";
// what last moved the page, on its root (`data-input`): a row the pointer moved to shows no ring
import "../open-focus";
import { cn } from "../utils";
import { Button } from "./button";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "./dialog";
import { Kbd } from "./form";

/** Whether the palette stands in its dialog (its field then has a Close on a phone). */
const InDialog = createContext(false);

function Command({ className, ...props }: ComponentProps<typeof CommandPrimitive>) {
  return (
    <CommandPrimitive
      data-slot="command"
      className={cn(
        "flex h-full w-full flex-col overflow-hidden rounded-lg bg-popover text-popover-foreground",
        className,
      )}
      {...props}
    />
  );
}

/** The palette in a dialog: `filter`, how a row scores against the search (cmdk's, else its own). */
function CommandDialog({
  title,
  description,
  children,
  open,
  onOpenChange,
  onCloseAutoFocus,
  filter,
}: {
  title: string;
  /** Its line for assistive technology (none: the title alone). */
  description?: string;
  children: ReactNode;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onCloseAutoFocus?: (e: Event) => void;
  filter?: ComponentProps<typeof CommandPrimitive>["filter"];
}) {
  // a palette has no trigger: closed, the keyboard goes back to the control that had it, unless the app put it elsewhere
  const giveBack = useOpenerFocus(open);
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        layout="sections"
        size="wide"
        className="top-[18%] bottom-auto"
        showCloseButton={false}
        onCloseAutoFocus={(e) => {
          onCloseAutoFocus?.(e);
          if (!e.defaultPrevented) giveBack(e);
        }}
        {...(description === undefined ? { "aria-describedby": undefined } : {})}
      >
        <DialogTitle className="sr-only">{title}</DialogTitle>
        {description === undefined ? null : <DialogDescription className="sr-only">{description}</DialogDescription>}
        <SheetHandle className="hidden phone:block" />
        <InDialog value={true}>
          <Command
            loop
            {...(filter === undefined ? {} : { filter })}
            className="min-h-0 [&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:py-1.5 [&_[cmdk-group-heading]]:section-label"
          >
            {children}
          </Command>
        </InDialog>
      </DialogContent>
    </Dialog>
  );
}

/** The palette's field: its icon, the input, and on a phone a Close at its end (the sheet has no other close but its
 *  scrim). */
function CommandInput({ className, ...props }: ComponentProps<typeof CommandPrimitive.Input>) {
  const inDialog = useContext(InDialog);
  return (
    <div data-slot="command-input-wrapper" className="relative flex shrink-0 items-center">
      <SearchIcon
        className="pointer-events-none absolute left-4 size-icon shrink-0 text-muted-foreground"
        aria-hidden="true"
      />
      <CommandPrimitive.Input
        data-slot="command-input"
        className={cn(
          "flex h-control-lg w-full border-b border-input bg-transparent pr-4 pl-11 text-field outline-hidden placeholder:text-muted-foreground disabled:opacity-(--opacity-disabled)",
          inDialog && "phone:pr-14",
          className,
        )}
        {...props}
      />
      {inDialog ? (
        <DialogClose asChild>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Close"
            className="absolute right-2 hidden phone:inline-flex"
          >
            <XIcon aria-hidden="true" />
          </Button>
        </DialogClose>
      ) : null}
    </div>
  );
}

function CommandList({ className, ...props }: ComponentProps<typeof CommandPrimitive.List>) {
  return (
    <CommandPrimitive.List
      data-slot="command-list"
      className={cn(
        "max-h-[min(26rem,60dvh)] scroll-fade overflow-x-hidden overflow-y-auto overscroll-contain p-2",
        className,
      )}
      {...props}
    />
  );
}

function CommandEmpty(props: ComponentProps<typeof CommandPrimitive.Empty>) {
  return (
    <CommandPrimitive.Empty
      data-slot="command-empty"
      className="py-8 text-center text-body text-muted-foreground"
      {...props}
    />
  );
}

function CommandGroup({ className, ...props }: ComponentProps<typeof CommandPrimitive.Group>) {
  return (
    <CommandPrimitive.Group
      data-slot="command-group"
      className={cn("overflow-hidden text-foreground [&:not(:first-child)]:mt-1", className)}
      {...props}
    />
  );
}

/** A row: a target tall (44 px under a finger), the cursor's in the hover step with the ring inside it: the row the
 *  keys would run, which keeps no focus of its own (the search field holds it). */
function CommandItem({ className, ...props }: ComponentProps<typeof CommandPrimitive.Item>) {
  return (
    <CommandPrimitive.Item
      data-slot="command-item"
      className={cn(
        "relative flex min-h-target cursor-default items-center gap-2 rounded-sm px-2 py-1.5 text-body outline-none select-none data-[disabled=true]:pointer-events-none data-[disabled=true]:dim-off data-[selected=true]:bg-hover data-[selected=true]:text-hover-foreground data-[selected=true]:outline-(length:--focus-width) data-[selected=true]:outline-offset-(--focus-offset-inset) data-[selected=true]:outline-ring data-[selected=true]:outline-solid in-data-[input=pointer]:data-[selected=true]:outline-none [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-icon-sm [&_svg:not([class*='text-'])]:text-muted-foreground",
        className,
      )}
      {...props}
    />
  );
}

/** A row's shortcut: a key's chip at its end, gone under a finger. */
function CommandShortcut({ className, ...props }: ComponentProps<"kbd">) {
  return (
    <Kbd
      data-slot="command-shortcut"
      className={cn("ml-auto tabular-nums pointer-coarse:hidden", className)}
      {...props}
    />
  );
}

export { Command, CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList, CommandShortcut };
