// SPDX-License-Identifier: MPL-2.0
// A toolbar (Base UI's Toolbar, MIT): controls reached as one WAI-ARIA toolbar, one Tab stop with the arrows along it,
// wrapping at its ends. Its buttons are the kit's; a switch says it is on by `pressed`, and a button may open a menu or
// a popover. Any other control joins it as a `ToolbarItem` (a control cluster's button keeps its look). A `split` group
// is one capsule with hairlines between its buttons. Named by `label`.

import { Toolbar as ToolbarPrimitive } from "@base-ui/react/toolbar";
import type { ComponentProps, ReactElement, ReactNode } from "react";

import { cn } from "../utils";
import { Button } from "./button";

/** The toolbar, its controls along `orientation`; `label` names it. */
function Toolbar({
  label,
  orientation = "horizontal",
  className,
  children,
  ...props
}: {
  label: string;
  orientation?: "horizontal" | "vertical";
  className?: string;
  children: ReactNode;
} & Omit<ComponentProps<"div">, "children" | "className">) {
  return (
    <ToolbarPrimitive.Root
      data-slot="toolbar"
      aria-label={label}
      orientation={orientation}
      className={cn("flex items-center gap-1", orientation === "vertical" ? "flex-col" : "flex-row", className)}
      {...props}
    >
      {children}
    </ToolbarPrimitive.Root>
  );
}

/** A toolbar button: the kit's (`ghost` by default), reached by the arrow keys; `pressed` for a switch. */
function ToolbarButton({
  pressed,
  variant = "ghost",
  size = "sm",
  disabled,
  ref,
  ...props
}: ComponentProps<typeof Button> & { pressed?: boolean }) {
  return (
    <ToolbarPrimitive.Button
      data-slot="toolbar-button"
      // a control off stays in reach of the arrows, its reason in its tooltip
      focusableWhenDisabled
      disabled={disabled === true}
      {...(pressed === undefined ? {} : { "aria-pressed": pressed })}
      ref={ref}
      render={<Button variant={variant} size={size} {...props} />}
    />
  );
}

/** Any control in the toolbar, reached by the arrow keys: its child (a cluster's button, or a menu's or popover's
 *  trigger round one), rendered as it is. */
function ToolbarItem({
  children,
  ...props
}: { children: ReactElement } & Omit<ComponentProps<typeof ToolbarPrimitive.Button>, "render" | "children">) {
  return <ToolbarPrimitive.Button focusableWhenDisabled {...props} render={children} />;
}

/** Controls that belong together, named by `label` where it says more than its controls do; `split`, one flat
 *  capsule. */
function ToolbarGroup({
  label,
  split = false,
  className,
  children,
}: {
  label?: string;
  split?: boolean;
  className?: string;
  children: ReactNode;
}) {
  return (
    <ToolbarPrimitive.Group
      data-slot="toolbar-group"
      data-split={split ? "" : undefined}
      {...(label === undefined ? {} : { "aria-label": label })}
      className={cn(
        "flex items-center gap-1 in-data-[orientation=vertical]:flex-col",
        split &&
          "gap-0 rounded-md bg-tint [&>*]:rounded-none [&>*+*]:hairline-l [&>*+*[aria-pressed=true]]:[box-shadow:inset_1px_0_0_var(--border),inset_0_0_0_1px_var(--selected-border)] [&>*:first-child]:rounded-l-md [&>*:last-child]:rounded-r-md",
        className,
      )}
    >
      {children}
    </ToolbarPrimitive.Group>
  );
}

/** The thin line between two groups, across the toolbar. */
function ToolbarSeparator({ className }: { className?: string }) {
  return (
    <ToolbarPrimitive.Separator
      data-slot="toolbar-separator"
      className={cn(
        "shrink-0 bg-border data-[orientation=horizontal]:mx-0.5 data-[orientation=horizontal]:h-px data-[orientation=horizontal]:w-4 data-[orientation=vertical]:my-0.5 data-[orientation=vertical]:h-4 data-[orientation=vertical]:w-px",
        className,
      )}
    />
  );
}

export { Toolbar, ToolbarButton, ToolbarGroup, ToolbarItem, ToolbarSeparator };
