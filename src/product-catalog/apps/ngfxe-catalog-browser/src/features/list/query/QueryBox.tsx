// SPDX-License-Identifier: MPL-2.0
// The query box: free text and the filter language in one field (`model/filter.ts`), completing field names and, after
// a colon, a field's values with their counts. `/` focuses it; the arrows move through the completions, Tab or Enter
// takes one, Escape closes them and, pressed again, leaves the box. Its text is a draft (`useQueryDraft.ts`): Enter
// and leaving the box write it to the address at once.

import { CircleHelpIcon, XIcon } from "lucide-react";
import { type ReactNode, useId, useMemo, useRef, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Input } from "@ngfxe/ui-kit/components/form";

import type { Catalogue } from "../../../model/fields.ts";
import { type Issue, completeQuery, withoutTermAt } from "../../../model/filter.ts";
import type { Row } from "../../../model/wire.ts";
import { Completions, optionId } from "./Completions.tsx";
import { FilterHelp } from "./FilterHelp.tsx";

export function QueryBox({
  value,
  onChange,
  onCommit,
  issues,
  catalogue,
  rowsFor,
  placeholder,
}: {
  value: string;
  onChange: (next: string) => void;
  /** Writes the text to the address now. */
  onCommit: () => void;
  /** What the query could not read: the box is marked, and the list says why. */
  issues: readonly Issue[];
  catalogue: Catalogue;
  /** The rows that would pass a query with the current filters, which a completion counts. */
  rowsFor: (query: string) => readonly Row[];
  placeholder: string;
}): ReactNode {
  const input = useRef<HTMLInputElement>(null);
  const list = useId();
  const [help, setHelp] = useState(false);
  const [cursor, setCursor] = useState(0);
  const [open, setOpen] = useState(false);
  const [picked, setPicked] = useState(0);

  const completion = useMemo(
    () => (open ? completeQuery(value, cursor, catalogue, rowsFor(withoutTermAt(value, cursor))) : null),
    [open, value, cursor, catalogue, rowsFor],
  );
  const options = completion?.options ?? [];
  const at = Math.min(picked, Math.max(0, options.length - 1));

  const take = (i: number) => {
    const option = options[i];
    if (completion === null || option === undefined) return;
    // a value is followed by a space (its term is whole); a field's name by its colon alone
    const whole = !option.insert.endsWith(":");
    const next =
      value.slice(0, completion.from) +
      option.insert +
      (whole ? " " : "") +
      value.slice(completion.to).replace(/^ /, whole ? "" : " ");
    const caret = completion.from + option.insert.length + (whole ? 1 : 0);
    onChange(next);
    setCursor(caret);
    setPicked(0);
    window.requestAnimationFrame(() => {
      input.current?.focus();
      input.current?.setSelectionRange(caret, caret);
    });
  };

  return (
    <div className="flex min-w-0 flex-1 items-center gap-2">
      <div className="relative min-w-0 flex-1">
        <Input
          ref={input}
          type="text"
          role="combobox"
          aria-label="Search and filter"
          data-query=""
          aria-expanded={options.length > 0}
          aria-controls={list}
          aria-autocomplete="list"
          {...(options.length > 0 ? { "aria-activedescendant": optionId(list, at) } : {})}
          aria-invalid={issues.length > 0}
          autoComplete="off"
          spellCheck={false}
          enterKeyHint="search"
          value={value}
          placeholder={placeholder}
          onChange={(e) => {
            onChange(e.target.value);
            setCursor(e.target.selectionStart ?? e.target.value.length);
            setOpen(true);
            setPicked(0);
          }}
          onSelect={(e) => setCursor(e.currentTarget.selectionStart ?? 0)}
          onFocus={() => setOpen(true)}
          onBlur={() => {
            setOpen(false);
            onCommit();
          }}
          onKeyDown={(e) => {
            if (options.length > 0) {
              if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                e.preventDefault();
                setPicked((at + (e.key === "ArrowDown" ? 1 : options.length - 1)) % options.length);
                return;
              }
              if (e.key === "Tab" || e.key === "Enter") {
                e.preventDefault();
                take(at);
                return;
              }
            }
            if (e.key === "Enter") onCommit();
            if (e.key === "Escape") {
              if (open && options.length > 0) setOpen(false);
              else e.currentTarget.blur();
            }
          }}
        />
        {options.length > 0 ? (
          <Completions id={list} options={options} at={at} onTake={take} onPoint={setPicked} />
        ) : null}
      </div>
      {value === "" ? null : (
        <Button
          variant="ghost"
          size="icon"
          aria-label="Remove the query"
          onClick={() => {
            onChange("");
            onCommit();
            input.current?.focus();
          }}
        >
          <XIcon aria-hidden="true" />
        </Button>
      )}
      <Button
        variant="outline"
        size="icon"
        aria-label="Writing a filter"
        aria-haspopup="dialog"
        onClick={() => setHelp(true)}
      >
        <CircleHelpIcon aria-hidden="true" />
      </Button>
      <FilterHelp
        open={help}
        onClose={() => setHelp(false)}
        onTry={(example) => {
          onChange(example);
          onCommit();
          setHelp(false);
        }}
      />
    </div>
  );
}
