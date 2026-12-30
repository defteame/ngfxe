// SPDX-License-Identifier: MPL-2.0
// A field that filters a list (a tree's rows, a gallery): a magnifier before the text and, while it holds words, a
// clear button at its end (`clearLabel`) that empties it and keeps the focus, its ring over the field's own edge where
// they meet. The browser's own clear mark is hidden.
//
// Escape typed in it clears its words before it closes or leaves anything: while it holds words it takes the key ahead
// of the page and of the dialog, sheet or menu around it (Radix hears Escape at the document, on its way down to the
// field, so a handler on the field itself comes too late). The next Escape is theirs. An overlay closed from elsewhere
// by an Escape of its own (Android's Back) is not the field's.

import { SearchIcon, XIcon } from "lucide-react";
import { useEffect, useEffectEvent, useRef, type ComponentProps } from "react";

import { cn } from "../utils";
import { Input } from "./form";
import { interactive } from "./interactive";

function SearchField({
  value,
  onValueChange,
  clearLabel,
  size,
  className,
  ...props
}: Omit<ComponentProps<typeof Input>, "value" | "onChange" | "type" | "className"> & {
  value: string;
  onValueChange: (value: string) => void;
  /** The clear button's name ("Clear the filter"). */
  clearLabel: string;
  /** Its place in the layout (on the field's box). */
  className?: string;
}) {
  const field = useRef<HTMLInputElement>(null);
  const escape = useEffectEvent((e: KeyboardEvent) => {
    // one that ends a word being composed is the input method's
    if (e.key !== "Escape" || e.isComposing || e.target !== field.current) return;
    e.preventDefault();
    e.stopPropagation();
    onValueChange("");
  });
  const holds = value !== "";
  useEffect(() => {
    if (!holds) return undefined;
    window.addEventListener("keydown", escape, true);
    return () => {
      window.removeEventListener("keydown", escape, true);
    };
  }, [holds]);
  return (
    <div data-slot="search-field" className={cn("relative flex min-w-0 items-center", className)}>
      <SearchIcon
        aria-hidden="true"
        className="pointer-events-none absolute left-2.5 size-icon-xs shrink-0 text-muted-foreground"
      />
      <Input
        ref={field}
        type="search"
        size={size}
        value={value}
        className="pr-(--spacing-control-sm) pl-8 [&::-webkit-search-cancel-button]:hidden"
        onChange={(e) => {
          onValueChange(e.target.value);
        }}
        {...props}
      />
      {value === "" ? null : (
        <button
          type="button"
          aria-label={clearLabel}
          data-slot="search-field-clear"
          className={cn(
            // its box reaches the field's edge (its own edge clear, its fill inside the field's line), so its ring lies
            // over the field's line where they meet: one line, never the field's grey edge beside the ring
            interactive({ focus: "outside", hit: true, fill: "quiet", icon: "xs" }),
            "absolute inset-y-0 right-0 flex w-control-sm items-center justify-center rounded-r-md border border-transparent bg-clip-padding text-muted-foreground not-disabled:hover:text-foreground",
          )}
          onClick={() => {
            onValueChange("");
            field.current?.focus();
          }}
        >
          <XIcon aria-hidden="true" />
        </button>
      )}
    </div>
  );
}

export { SearchField };
