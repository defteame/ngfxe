// SPDX-License-Identifier: MPL-2.0
// Radio cards: one of a few choices that each need a line of words (Radix's RadioGroup). Words lead: the title on the
// first line, a note under it, the radio at the end level with the first line, which stands where a field's text does
// (a one-line card is a field's height). The radio shows the control and its state (a field's edge, `--input`, 3:1;
// chosen, the hue's ring and dot), so the card is a clickable card's hairline on the card's fill; the chosen card takes
// the selection's tint and a soft line of the hue (its radio carries the state), its title a step stronger. No icon:
// the words tell the choices apart.

import * as RadioGroupPrimitive from "@radix-ui/react-radio-group";
import type { ComponentProps, ReactNode } from "react";

import { cn } from "../utils";
import { cardButton } from "./card";
import { interactive } from "./interactive";

function RadioCards({ className, ...props }: ComponentProps<typeof RadioGroupPrimitive.Root>) {
  return <RadioGroupPrimitive.Root data-slot="radio-cards" className={cn("grid gap-2", className)} {...props} />;
}

function RadioCard({
  className,
  title,
  note,
  ...props
}: Omit<ComponentProps<typeof RadioGroupPrimitive.Item>, "title" | "children"> & {
  title: ReactNode;
  note?: ReactNode;
}) {
  return (
    <RadioGroupPrimitive.Item
      data-slot="radio-card"
      // its title whole in a tooltip, where it is cut
      title={typeof title === "string" ? title : undefined}
      className={cn(
        interactive({}),
        cardButton,
        "flex w-full min-w-0 items-start gap-3 px-row-x py-[calc(var(--spacing-field-lead)-1px)] text-left data-[state=checked]:border-selected-border data-[state=checked]:bg-selected-card data-[state=checked]:not-disabled:hover:border-selected-border",
        className,
      )}
      {...props}
    >
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate text-body font-strong text-foreground">{title}</span>
        {note ? <span className="text-note text-muted-foreground">{note}</span> : null}
      </span>
      <span aria-hidden="true" className="flex h-(--text-body--line-height) shrink-0 items-center">
        <span
          data-slot="radio-card-dot"
          className="grid size-(--spacing-check) place-items-center rounded-full border border-input in-data-[state=checked]:border-primary in-data-[state=checked]:bg-primary"
        >
          <RadioGroupPrimitive.Indicator className="size-[calc(var(--spacing-check)*0.4)] rounded-full bg-primary-foreground" />
        </span>
      </span>
    </RadioGroupPrimitive.Item>
  );
}

export { RadioCard, RadioCards };
