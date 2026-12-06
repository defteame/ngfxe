// SPDX-License-Identifier: MPL-2.0
// A number of the editor's, typed in: a field typed into as every field of the editor is (`./typed.ts`:
// applied whole at Enter or on leaving the field, one step of the history; Escape puts the value back; left with words
// it does not take, the value is put back and why is said). The arrows step it (1, Shift 10, Alt a tenth where it
// takes tenths), each step applied; "+10", "*2" or "/2" work on the number it shows, and so does "-3" where the number
// is never below 0 (a signed one's "-3" is −3). A value its field does not take is said under it in the field's words,
// and not applied. Several things of one number apart (two points' x) show it mixed: a number typed sets them all.

import { useContext, useId, type KeyboardEvent } from "react";

import { Input, Label } from "@ngfxe/ui-kit/components/form";
import { PrefixInput } from "@ngfxe/ui-kit/components/prefix-input";

import { SessionContext } from "./session";
import { useTarget } from "./target";
import { useTyped } from "./typed";
import { refuse } from "./voice";
import { roundHundredths } from "../../shared/lib/round";

/** What a typed number is taken as: its value, or why not. */
export type Taken = { readonly value: number } | { readonly error: string };

/** The number typed in `text`, as it stands or worked on the value shown (`was`): "+10", "*2", "/2", and "-3" where the
 *  number is not `signed`. None where it is no number. */
export function numberOf(text: string, was: number | null, signed = false): number | null {
  const t = text.trim();
  const op = /^([+*/-])\s*(\d+(?:\.\d+)?)$/.exec(t);
  const worked = op !== null && was !== null && (op[1] !== "-" || !signed || /^-\s/.test(t));
  if (worked) {
    const n = Number(op[2]);
    switch (op[1]) {
      case "+":
        return was + n;
      case "-":
        return was - n;
      case "*":
        return was * n;
      default:
        return n === 0 ? null : was / n;
    }
  }
  if (!/^-?\d+(?:\.\d+)?$/.test(t)) return null;
  return Number(t);
}

/** A number shown: to hundredths, no trailing zeros. */
const shownOf = (v: number): string => String(roundHundredths(v));

/** A number field: its label, its value (null: mixed, several things of different values), what it
 *  takes (`take`: the value, or why not, in words), whether its arrows step a tenth with Alt (`fine`) and its "-3" is
 *  −3 (`signed`), what applies a value (`apply`: one step), and its name for the browser's scenes (`field`: its
 *  `data-field`). With a `prefix` (a coordinate's X, Y, W, H) the word stands inside the field and the label is its
 *  name alone, so two of them share a row with no label over each. */
export function NumberField({
  label,
  value,
  take,
  apply,
  fine = false,
  signed = false,
  note,
  field,
  prefix,
}: {
  label: string;
  value: number | null;
  take: (n: number) => Taken;
  apply: (n: number) => void;
  fine?: boolean;
  signed?: boolean;
  note?: string;
  field?: string;
  prefix?: string;
}) {
  const id = useId();
  const session = useContext(SessionContext);
  // a field's height under a finger (a field with its letter inside has no label over it to share its target)
  const finger = useTarget().control !== undefined;
  const typed = useTyped<number>({
    value: value === null ? "" : shownOf(value),
    read: (t) => {
      const n = numberOf(t, value, signed);
      if (n === null) {
        return {
          error: signed
            ? "A number, or arithmetic on it: +10, - 3, *2, /2."
            : "A number, or arithmetic on it: +10, -3, *2, /2.",
        };
      }
      return take(n);
    },
    take: (n) => {
      if (n !== value) apply(n);
      return null;
    },
    end: () => undefined,
    quiet: true,
    left: (words) => {
      if (session !== null) refuse(session, `${label} not changed: ${words}`);
    },
  });
  const said = typed.error ?? note;
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if ((e.key === "ArrowUp" || e.key === "ArrowDown") && value !== null) {
      e.preventDefault();
      const by = (e.shiftKey ? 10 : e.altKey && fine ? 0.1 : 1) * (e.key === "ArrowUp" ? 1 : -1);
      typed.put(shownOf(value + by));
    } else typed.onKeyDown(e);
  };
  const props = {
    id,
    size: finger ? "default" : "sm",
    mono: true,
    inputMode: "decimal",
    "data-field": field,
    value: typed.value,
    placeholder: value === null ? "Mixed" : undefined,
    "aria-invalid": typed.error !== null ? true : undefined,
    "aria-describedby": said === undefined ? undefined : `${id}-said`,
    onChange: typed.onChange,
    onKeyDown,
    onBlur: typed.onBlur,
  } as const;
  return (
    <div className="flex min-w-0 flex-col gap-1">
      {prefix === undefined ? (
        <>
          <Label htmlFor={id} tone="muted">
            {label}
          </Label>
          <Input {...props} />
        </>
      ) : (
        <PrefixInput prefix={prefix} aria-label={label} {...props} />
      )}
      {said === undefined ? null : (
        <p
          id={`${id}-said`}
          className={typed.error === null ? "text-note text-muted-foreground" : "text-note text-destructive"}
        >
          {said}
        </p>
      )}
    </div>
  );
}
