// SPDX-License-Identifier: MPL-2.0
// A choice that is a whole row (what to do after a failure, how to stop a phone): its icon in a tile, its title (with
// an optional tag) and a line saying what it does. A clickable card: the hairline on the card's fill, the tint under the
// pointer; a recommended one in the selection's line and tint, its icon in the hue; one that loses something in the
// destructive tone's tint, edge and words (`docs/architecture/ui.md`, Outlines: a tone). Named by its title, described
// by its line.

import { useId, type ComponentProps, type ReactNode } from "react";

import { cn } from "../utils";
import { cardButton } from "./card";
import { interactive } from "./interactive";

const TONES = {
  neutral:
    "border-border [&_[data-slot=choice-row-icon]]:bg-tint [&_[data-slot=choice-row-icon]]:text-muted-foreground",
  recommended:
    "border-selected-border not-disabled:hover:border-selected-border demo-hover:border-selected-border bg-selected-card [&_[data-slot=choice-row-icon]]:bg-primary-tint [&_[data-slot=choice-row-icon]]:text-primary",
  destructive:
    "border-destructive-edge not-disabled:hover:border-destructive-edge demo-hover:border-destructive-edge bg-destructive-tint [&_[data-slot=choice-row-icon]]:bg-destructive-tint [&_[data-slot=choice-row-icon]]:text-destructive [&_[data-slot=choice-row-title]]:text-destructive",
} as const;

/** A choice of a row: `icon`, `title`, `tag` after it (a badge), `description` its line; `tone`. */
function ChoiceRow({
  icon,
  title,
  tag,
  description,
  tone = "neutral",
  className,
  ...props
}: {
  icon?: ReactNode;
  title: ReactNode;
  tag?: ReactNode;
  description?: ReactNode;
  tone?: keyof typeof TONES;
} & Omit<ComponentProps<"button">, "title">) {
  const id = useId();
  const said = description !== undefined && description !== null && description !== "";
  return (
    <button
      type="button"
      data-slot="choice-row"
      data-tone={tone}
      aria-labelledby={`${id}-t`}
      {...(said ? { "aria-describedby": `${id}-d` } : {})}
      className={cn(
        interactive({ focus: "outside", icon: "sm" }),
        cardButton,
        // a title alone level with its icon's tile; with a line under it, the title on the tile's line
        "flex w-full gap-3 px-4 py-3 text-left",
        said ? "items-start" : "items-center",
        TONES[tone],
        className,
      )}
      {...props}
    >
      {icon === undefined ? null : (
        <span
          data-slot="choice-row-icon"
          aria-hidden="true"
          className="grid size-control-sm shrink-0 place-items-center rounded-md"
        >
          {icon}
        </span>
      )}
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <span
            id={`${id}-t`}
            data-slot="choice-row-title"
            className="text-body font-strong text-pretty text-foreground"
          >
            {title}
          </span>
          {tag}
        </span>
        {said ? (
          <span id={`${id}-d`} className="text-body text-muted-foreground">
            {description}
          </span>
        ) : null}
      </span>
    </button>
  );
}

export { ChoiceRow };
