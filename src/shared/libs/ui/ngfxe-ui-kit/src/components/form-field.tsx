// SPDX-License-Identifier: MPL-2.0
// A dialog's field (a message's number, a skin's new name): its label over its control, then a help line and an error
// line as notes under it; stacked at every width. The label is muted at the normal weight, an optional field marked so.
// The control (its one child) gets the id, the lines under it as its description (keeping its own) and, while there
// is an error, `aria-invalid`.

import { cloneElement, isValidElement, useId, type ReactElement, type ReactNode } from "react";

import { cn } from "../utils";
import { Label } from "./form";

/** What the field gives its control. */
interface FieldProps {
  id?: string;
  "aria-describedby"?: string;
  "aria-invalid"?: boolean;
}

/** A dialog's field: `label` its words, `optional` marked after them (`true`: "(optional)"), `help` and
 *  `error` the lines under its control. */
function FormField({
  label,
  optional,
  help,
  error,
  id: given,
  className,
  children,
}: {
  label: ReactNode;
  optional?: boolean | string;
  help?: ReactNode;
  error?: ReactNode;
  /** The control's id (else one made here). */
  id?: string;
  className?: string;
  children: ReactElement<FieldProps>;
}) {
  const made = useId();
  const own = isValidElement(children) ? children.props : {};
  const id = given ?? own.id ?? made;
  const helpId = `${id}-help`;
  const errorId = `${id}-error`;
  const wrong = error !== undefined && error !== null && error !== false && error !== "";
  const said = help !== undefined && help !== null && help !== false && help !== "";
  const described = [own["aria-describedby"], said ? helpId : undefined, wrong ? errorId : undefined]
    .filter((d) => d !== undefined && d !== "")
    .join(" ");
  return (
    <div data-slot="form-field" className={cn("flex min-w-0 flex-col gap-1.5", className)}>
      <span className="flex flex-wrap items-baseline gap-x-1.5">
        <Label htmlFor={id} tone="muted">
          {label}
        </Label>
        {optional === undefined || optional === false ? null : (
          <span className="text-note text-muted-foreground">{optional === true ? "(optional)" : optional}</span>
        )}
      </span>
      {cloneElement(children, {
        id,
        ...(described === "" ? {} : { "aria-describedby": described }),
        ...(wrong ? { "aria-invalid": true } : {}),
      })}
      {said ? (
        <p id={helpId} data-slot="form-field-help" className="text-note text-muted-foreground">
          {help}
        </p>
      ) : null}
      {wrong ? (
        <p id={errorId} data-slot="form-field-error" className="text-note text-destructive">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** Dialog fields one under another, 16 px apart, at every width. */
function FormFields({ className, children }: { className?: string; children: ReactNode }) {
  return (
    <div data-slot="form-fields" className={cn("flex flex-col gap-4", className)}>
      {children}
    </div>
  );
}

export { FormField, FormFields };
