// SPDX-License-Identifier: MPL-2.0
// The settings row (`docs/architecture/ui.md#forms`): what it is | what you set. `FormRow` lays out a label cell and a
// control cell side by side where the form's container is 32 rem or wider (`@lg`; the label column
// `--spacing-form-label`, first lines level), else stacked. The label cell is a `RowHead`: the label, an ⓘ
// (`InfoToggle`) joined to its last word, and a `Caption` (an option's kind or state).
//
// A field centres its own text; a control led by words (`CheckRow`, `RadioRow`, `ReadOnlyValue`) carries the field's
// lead itself (`--spacing-field-lead`), so its first line stands where a field's text does and one line of it is a
// field's height. `ToggleRow` is a switch's row (a state that flips now). The ⓘ shows and hides the row's help
// (`RowHelp`); its hit area reaches 44 px without making the label's line taller.

import { cva, type VariantProps } from "class-variance-authority";
import { InfoIcon } from "lucide-react";
import { createContext, useContext, useId, useState, type ComponentProps, type ReactNode } from "react";

import { cn } from "../utils";
import { Checkbox } from "./checkbox";
import { Label, labelVariants } from "./form";
import { interactive } from "./interactive";
import { RadioGroupItem } from "./radio-group";
import { Switch } from "./switch";

/** Ids joined for `aria-describedby`, the empty left out (undefined: none). */
function ids(...list: (string | undefined | false)[]): string | undefined {
  const s = list.filter((x): x is string => typeof x === "string" && x !== "").join(" ");
  return s === "" ? undefined : s;
}

/** A control led by words: its first line where a field's text is, one line a field's height (two columns: the lead
 *  above and below; stacked: twice below), so checks one under another stand a finger's pitch apart; the last in its
 *  cell has no room below it, so the next row stands the form's gap from its words, as the eye reads it. */
const LEAD = "pb-[calc(2*var(--spacing-field-lead))] last:pb-0 @lg:py-(--spacing-field-lead)";

const captionVariants = cva("inline-flex min-w-0 items-baseline gap-1 text-note whitespace-nowrap", {
  variants: {
    /** The secondary words' (a kind), or the warning's (a change waiting). */
    tone: { muted: "text-muted-foreground", warning: "text-warning" },
  },
  defaultVariants: { tone: "muted" },
});

/** An option's kind or state in a few words, after a glyph (`icon`) or a dot (`dot`): no chip, no fill. */
function Caption({
  icon,
  dot = false,
  tone,
  className,
  children,
  ...props
}: ComponentProps<"span"> & VariantProps<typeof captionVariants> & { icon?: ReactNode; dot?: boolean }) {
  return (
    <span
      data-slot="caption"
      data-tone={tone ?? "muted"}
      className={cn(captionVariants({ tone }), className)}
      {...props}
    >
      {dot ? <span aria-hidden="true" className="size-1.5 shrink-0 self-center rounded-full bg-current" /> : null}
      {icon ? (
        <span aria-hidden="true" className="flex shrink-0 self-center [&>svg]:size-icon-xs">
          {icon}
        </span>
      ) : null}
      {children}
    </span>
  );
}

/** The ⓘ beside a label: shows and hides the help it names (`controls`). Named by its own `label`, never inside the
 *  label it stands by. */
function InfoToggle({
  label,
  open,
  onOpenChange,
  controls,
  className,
  ...props
}: Omit<ComponentProps<"button">, "onClick" | "children" | "aria-label"> & {
  label: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  controls?: string;
}) {
  return (
    <button
      type="button"
      data-slot="info-toggle"
      aria-label={label}
      aria-expanded={open}
      aria-controls={controls}
      className={cn(
        interactive({ focus: "apart", icon: "none" }),
        "relative inline rounded-sm align-middle text-muted-foreground transition-colors duration-(--dur-fast) not-disabled:hover:text-foreground aria-expanded:text-foreground not-disabled:pressed:text-foreground demo-hover:text-foreground",
        // its hit area: the target's height round its glyph, a finger's 44 px where one can touch; the line keeps its
        // height
        "after:absolute after:-inset-[calc((var(--spacing-target)-var(--spacing-icon-xs))/2)] any-pointer-coarse:after:-inset-[calc((var(--spacing-finger)-var(--spacing-icon-xs))/2)]",
        className,
      )}
      onClick={() => {
        onOpenChange(!open);
      }}
      {...props}
    >
      <InfoIcon aria-hidden="true" className="block size-icon-xs" />
    </button>
  );
}

/** What an ⓘ needs: its words, its state, and what it shows. */
interface Info {
  label: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  controls?: string;
}

/** A row's head: its label (`htmlFor` a field's; else `labelId` for a group's `aria-labelledby`), its ⓘ joined to the
 *  label's last word, and its caption (`captionId` for the control's `aria-describedby`), after the label, or under it
 *  in two columns (`columns`). */
function RowHead({
  label,
  htmlFor,
  labelId,
  caption,
  captionId,
  info,
  columns = false,
  className,
  ...props
}: Omit<ComponentProps<"div">, "children"> & {
  label: ReactNode;
  htmlFor?: string | undefined;
  labelId?: string | undefined;
  caption?: ReactNode;
  captionId?: string | undefined;
  info?: Info | undefined;
  columns?: boolean;
}) {
  return (
    <div
      data-slot="row-head"
      className={cn(
        "flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5",
        columns && "@lg:flex-col @lg:flex-nowrap @lg:items-start @lg:gap-0.5 @lg:pt-(--spacing-field-lead)",
        className,
      )}
      {...props}
    >
      <span className="min-w-0 text-body">
        {htmlFor === undefined ? (
          <span id={labelId} className={cn(labelVariants(), "inline")}>
            {label}
          </span>
        ) : (
          <Label id={labelId} htmlFor={htmlFor} className="inline">
            {label}
          </Label>
        )}
        {info ? (
          // the no-break space and the toggle one unit: the toggle wraps with the label's last word
          <span className="whitespace-nowrap">
            {" "}
            <InfoToggle {...info} />
          </span>
        ) : null}
      </span>
      {caption ? (
        <span id={captionId} data-slot="row-head-caption" className="flex min-w-0">
          {caption}
        </span>
      ) : null}
    </div>
  );
}

/** What a row's parts read: whether its help shows. */
const RowContext = createContext<{ helpOpen: boolean } | null>(null);

/** The ids a row's control takes: its label's (`aria-labelledby`), its caption's (`aria-describedby`). */
interface FormRowIds {
  labelId: string;
  captionId: string | undefined;
  /** The control's description: its caption. */
  describedBy: string | undefined;
  helpOpen: boolean;
}

/** A settings row: `label`, its `caption`, an ⓘ named `info` that shows and hides its `RowHelp`s (always shown without
 *  an ⓘ), and its controls; the control cell's children may be a function of the row's ids. */
function FormRow({
  label,
  htmlFor,
  labelId,
  caption,
  captionId,
  info,
  infoOpen,
  defaultInfoOpen = false,
  onInfoOpenChange,
  className,
  children,
  ...props
}: Omit<ComponentProps<"div">, "children"> & {
  label: ReactNode;
  htmlFor?: string | undefined;
  labelId?: string | undefined;
  caption?: ReactNode;
  captionId?: string | undefined;
  /** The ⓘ's words ("About Hardware revision"); none: the row's help shows. */
  info?: string | undefined;
  infoOpen?: boolean | undefined;
  defaultInfoOpen?: boolean;
  onInfoOpenChange?: ((open: boolean) => void) | undefined;
  children: ReactNode | ((row: FormRowIds) => ReactNode);
}) {
  const own = useId();
  const [kept, setKept] = useState(defaultInfoOpen);
  const open = info === undefined ? true : (infoOpen ?? kept);
  const lid = labelId ?? `${own}-l`;
  const cid = caption ? (captionId ?? `${own}-c`) : undefined;
  const controls = `${own}-x`;
  const row: FormRowIds = { labelId: lid, captionId: cid, describedBy: cid, helpOpen: open };
  return (
    <div
      data-slot="form-row"
      className={cn(
        "grid min-w-0 gap-x-(--spacing-form-gap) gap-y-1.5 @lg:grid-cols-[var(--spacing-form-label)_minmax(0,1fr)]",
        className,
      )}
      {...props}
    >
      <RowHead
        data-slot="form-row-label"
        columns
        label={label}
        htmlFor={htmlFor}
        labelId={lid}
        caption={caption}
        captionId={cid}
        info={
          info === undefined
            ? undefined
            : {
                label: info,
                open,
                controls,
                onOpenChange: (next) => {
                  if (infoOpen === undefined) setKept(next);
                  onInfoOpenChange?.(next);
                },
              }
        }
      />
      <div
        id={controls}
        data-slot="form-row-control"
        className="relative flex min-w-0 flex-col gap-2 [&>[data-slot=check-row]+[data-slot=check-row]]:-mt-2"
      >
        <RowContext.Provider value={{ helpOpen: open }}>
          {typeof children === "function" ? children(row) : children}
        </RowContext.Provider>
      </div>
    </div>
  );
}

/** A row's long help, a note under its control: shown while its row's ⓘ is open (always, in a row with no ⓘ). */
function RowHelp({ className, ...props }: ComponentProps<"p">) {
  const row = useContext(RowContext);
  return (
    <p
      data-slot="form-row-help"
      hidden={row !== null && !row.helpOpen}
      className={cn("text-note text-muted-foreground", className)}
      {...props}
    />
  );
}

/** A value shown, not set (a cover, a phone with no photo): the body's words, led as a field's text. */
function ReadOnlyValue({ className, ...props }: ComponentProps<"p">) {
  return (
    <p data-slot="read-only-value" className={cn("min-w-0 text-body text-foreground", LEAD, className)} {...props} />
  );
}

/** A line under an option's words (what it does, why it is off): the box's or the switch's description. */
function OptionNote({ id, note, data }: { id: string; note: ReactNode; data?: Record<`data-${string}`, string> }) {
  return (
    <span id={id} data-slot="option-note" className="text-note text-muted-foreground" {...data}>
      {note}
    </span>
  );
}

/** Whether a note has anything to say. */
const said = (note: ReactNode) => note !== undefined && note !== null && note !== false && note !== "";

/** A check and its words (a phone's option, a plug before the phone runs): the box on the words' first line, a `note`
 *  under them (why it is off); the words, not the note, dimmed when the box cannot change. */
function CheckRow({
  id,
  note,
  noteData,
  end,
  className,
  children,
  "aria-describedby": describedBy,
  ...box
}: Omit<ComponentProps<typeof Checkbox>, "children"> & {
  children: ReactNode;
  note?: ReactNode;
  /** The note's `data-` attributes. */
  noteData?: Record<`data-${string}`, string> | undefined;
  /** What stands at the row's end, centred on the words' first line (a count, a row's icon button). */
  end?: ReactNode;
}) {
  const own = useId();
  const boxId = id ?? own;
  const noted = said(note);
  return (
    <div data-slot="check-row" className={cn("flex min-w-0 items-start gap-2.5", LEAD, className)}>
      <span className="flex h-(--text-body--line-height) shrink-0 items-center">
        <Checkbox id={boxId} aria-describedby={ids(describedBy, noted && `${boxId}-note`)} {...box} />
      </span>
      <span className="flex min-w-0 flex-col gap-0.5">
        <Label tone="foreground" htmlFor={boxId} dim={box.disabled === true}>
          {children}
        </Label>
        {noted ? <OptionNote id={`${boxId}-note`} note={note} {...(noteData ? { data: noteData } : {})} /> : null}
      </span>
      {end === undefined || end === null ? null : (
        <span
          data-slot="check-row-end"
          className="ml-auto flex h-(--text-body--line-height) shrink-0 items-center gap-1"
        >
          {end}
        </span>
      )}
    </div>
  );
}

/** A radio and its words (a dialog's choice, in a `RadioGroup`), laid out as a check's row. */
function RadioRow({
  id,
  note,
  className,
  children,
  "aria-describedby": describedBy,
  ...item
}: Omit<ComponentProps<typeof RadioGroupItem>, "children"> & { children: ReactNode; note?: ReactNode }) {
  const own = useId();
  const itemId = id ?? own;
  const noted = said(note);
  return (
    <div data-slot="radio-row" className={cn("flex min-w-0 items-start gap-2.5", LEAD, className)}>
      <span className="flex h-(--text-body--line-height) shrink-0 items-center">
        <RadioGroupItem id={itemId} aria-describedby={ids(describedBy, noted && `${itemId}-note`)} {...item} />
      </span>
      <span className="flex min-w-0 flex-col gap-0.5">
        <Label tone="foreground" htmlFor={itemId} dim={item.disabled === true}>
          {children}
        </Label>
        {noted ? <OptionNote id={`${itemId}-note`} note={note} /> : null}
      </span>
    </div>
  );
}

/** A switch and its words, for a state that flips now (a running phone's plug, a page's toggle): the words at the
 *  start, the switch at the end, a field's height. */
function ToggleRow({
  id,
  note,
  noteData,
  className,
  children,
  "aria-describedby": describedBy,
  ...sw
}: Omit<ComponentProps<typeof Switch>, "children"> & {
  children: ReactNode;
  note?: ReactNode;
  noteData?: Record<`data-${string}`, string> | undefined;
}) {
  const own = useId();
  const swId = id ?? own;
  const noted = said(note);
  return (
    <div
      data-slot="toggle-row"
      className={cn("flex min-h-input min-w-0 items-center justify-between gap-3", className)}
    >
      <span className="flex min-w-0 flex-col gap-0.5">
        <Label tone="foreground" htmlFor={swId} dim={sw.disabled === true}>
          {children}
        </Label>
        {noted ? <OptionNote id={`${swId}-note`} note={note} {...(noteData ? { data: noteData } : {})} /> : null}
      </span>
      <Switch id={swId} aria-describedby={ids(describedBy, noted && `${swId}-note`)} {...sw} />
    </div>
  );
}

/** What a row's parts read of it (null: none round them). */
function useFormRow(): { helpOpen: boolean } | null {
  return useContext(RowContext);
}

export {
  Caption,
  CheckRow,
  FormRow,
  InfoToggle,
  RadioRow,
  ReadOnlyValue,
  RowHead,
  RowHelp,
  ToggleRow,
  captionVariants,
  useFormRow,
};
export type { FormRowIds };
