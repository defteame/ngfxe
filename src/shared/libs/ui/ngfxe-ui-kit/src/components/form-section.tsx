// SPDX-License-Identifier: MPL-2.0
// A section of a settings form that opens and closes. Its head (`SectionHead`'s band) holds the label at the rows'
// edge, a mark (`badge`, e.g. changed), the closed section's values (`summary`) and the chevron last; under a finger or
// in a form under 24 rem the summary takes a line of its own (two at most). A hairline between sections
// (`rule="always"`: above the first too); rows `--spacing-form-gap` apart.

import { ChevronDownIcon } from "lucide-react";
import { useId, useState, type ComponentProps, type ReactNode } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";
import { SectionLabel } from "./section-label";

function FormSection({
  title,
  summary,
  badge,
  open,
  defaultOpen = true,
  onOpenChange,
  rule = "between",
  className,
  children,
  ...props
}: Omit<ComponentProps<"section">, "title"> & {
  title: ReactNode;
  /** The section's values in a line, shown while it is closed. */
  summary?: ReactNode;
  /** A mark beside the label (that the section differs from its defaults). */
  badge?: ReactNode;
  open?: boolean | undefined;
  defaultOpen?: boolean;
  onOpenChange?: ((open: boolean) => void) | undefined;
  /** Its hairline: between sections, or above every one (the first too). */
  rule?: "between" | "always";
}) {
  const id = useId();
  const [kept, setKept] = useState(defaultOpen);
  const shown = open ?? kept;
  const set = (next: boolean) => {
    if (open === undefined) setKept(next);
    onOpenChange?.(next);
  };
  const told = !shown && summary !== undefined && summary !== null && summary !== "";
  const described = [badge ? `${id}-m` : "", told ? `${id}-s` : ""].filter((x) => x !== "").join(" ");
  return (
    <section
      data-slot="form-section"
      data-open={shown ? "" : undefined}
      className={cn("flex min-w-0 flex-col py-2", rule === "always" ? "border-t" : "not-first:border-t", className)}
      {...props}
    >
      <h3 className="flex min-w-0">
        <button
          type="button"
          id={`${id}-h`}
          aria-expanded={shown}
          aria-controls={`${id}-b`}
          aria-describedby={described === "" ? undefined : described}
          className={cn(
            interactive({ focus: "apart", hit: true, icon: "none" }),
            "group/head flex min-h-control-sm w-full min-w-0 flex-wrap content-center items-center gap-x-3 gap-y-0.5 rounded-md text-left",
            // its values on a line of their own: a head of two lines, a card's height
            told && "@max-sm:min-h-card pointer-coarse:min-h-card",
          )}
          onClick={() => {
            set(!shown);
          }}
        >
          <SectionLabel asChild>
            <span className="shrink-0 whitespace-nowrap transition-colors duration-(--dur-fast) group-hover/head:text-foreground group-active/head:text-foreground group-data-pressed/head:text-foreground">
              {title}
            </span>
          </SectionLabel>
          {badge ? (
            <span id={`${id}-m`} aria-hidden="true" className="flex shrink-0">
              {badge}
            </span>
          ) : null}
          {told ? (
            <span
              id={`${id}-s`}
              aria-hidden="true"
              title={typeof summary === "string" ? summary : undefined}
              data-slot="form-section-summary"
              className="min-w-0 flex-1 basis-0 truncate text-right text-note text-muted-foreground @max-sm:order-last @max-sm:line-clamp-2 @max-sm:basis-full @max-sm:text-left @max-sm:whitespace-normal pointer-coarse:order-last pointer-coarse:line-clamp-2 pointer-coarse:basis-full pointer-coarse:text-left pointer-coarse:whitespace-normal"
            >
              {summary}
            </span>
          ) : null}
          <ChevronDownIcon
            aria-hidden="true"
            className={cn(
              "ml-auto size-icon-xs shrink-0 text-muted-foreground transition-transform duration-(--dur) group-hover/head:text-foreground",
              shown && "rotate-180",
            )}
          />
        </button>
      </h3>
      <div
        id={`${id}-b`}
        role="region"
        aria-labelledby={`${id}-h`}
        hidden={!shown}
        data-slot="form-section-body"
        // its first row under the head's ring by the ring's reach and a gap, so the ring never lies on a field's edge
        className="flex min-w-0 flex-col gap-(--spacing-form-gap) pt-2 pb-4"
      >
        {children}
      </div>
    </section>
  );
}

export { FormSection };
