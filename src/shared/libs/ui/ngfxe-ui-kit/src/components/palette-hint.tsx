// SPDX-License-Identifier: MPL-2.0
// The command palette's hint in a top bar: a button in a search field's look that opens the palette, with the
// platform's key (`showKeys`: none without a keyboard). From the bar's width `from` (the nearest container's, or
// `@container/page`) it is a field with its words and key at `--spacing-bar-field`; under that width its icon alone,
// drawn as the bar's other icons are (a ghost icon button: no fill at rest, the hover and held steps over the bar, a
// field's grey there read as a hover that stuck). Its hit area reaches 44 px.

import { SearchIcon } from "lucide-react";

import { cn } from "../utils";
import { Kbd } from "./form";
import { interactive } from "./interactive";

/** The platform's keys for the palette: ⌘K on a Mac, Ctrl+K elsewhere. */
export function paletteKeys(): string {
  const p = typeof navigator === "undefined" ? "" : navigator.platform;
  return /Mac|iPhone|iPad/.test(p) ? "⌘K" : "Ctrl+K";
}

/** The hint's shapes by the bar's width it is a field from: the field, its words, its key. */
const FROM = {
  "3xl": [
    "@max-3xl:size-control-sm @max-3xl:after:-inset-y-[calc(var(--spacing-hit)+1px)] @max-3xl:justify-center @max-3xl:border-transparent @max-3xl:bg-transparent @max-3xl:not-disabled:hover:bg-hover @max-3xl:aria-expanded:bg-hover @max-3xl:pressed:bg-pressed @max-3xl:demo-hover:bg-hover @max-3xl:px-0 @3xl:w-56",
    "@max-3xl:sr-only",
    "@max-3xl:hidden",
  ],
  "5xl": [
    "@max-5xl:size-control-sm @max-5xl:after:-inset-y-[calc(var(--spacing-hit)+1px)] @max-5xl:justify-center @max-5xl:border-transparent @max-5xl:bg-transparent @max-5xl:not-disabled:hover:bg-hover @max-5xl:aria-expanded:bg-hover @max-5xl:pressed:bg-pressed @max-5xl:demo-hover:bg-hover @max-5xl:px-0 @5xl:w-56",
    "@max-5xl:sr-only",
    "@max-5xl:hidden",
  ],
  "7xl": [
    "@max-7xl:size-control-sm @max-7xl:after:-inset-y-[calc(var(--spacing-hit)+1px)] @max-7xl:justify-center @max-7xl:border-transparent @max-7xl:bg-transparent @max-7xl:not-disabled:hover:bg-hover @max-7xl:aria-expanded:bg-hover @max-7xl:pressed:bg-pressed @max-7xl:demo-hover:bg-hover @max-7xl:px-0 @7xl:w-56",
    "@max-7xl:sr-only",
    "@max-7xl:hidden",
  ],
  "page-3xl": [
    "@max-3xl/page:size-control-sm @max-3xl/page:after:-inset-y-[calc(var(--spacing-hit)+1px)] @max-3xl/page:justify-center @max-3xl/page:border-transparent @max-3xl/page:bg-transparent @max-3xl/page:not-disabled:hover:bg-hover @max-3xl/page:aria-expanded:bg-hover @max-3xl/page:pressed:bg-pressed @max-3xl/page:demo-hover:bg-hover @max-3xl/page:px-0 @3xl/page:w-56",
    "@max-3xl/page:sr-only",
    "@max-3xl/page:hidden",
  ],
  "page-5xl": [
    "@max-5xl/page:size-control-sm @max-5xl/page:after:-inset-y-[calc(var(--spacing-hit)+1px)] @max-5xl/page:justify-center @max-5xl/page:border-transparent @max-5xl/page:bg-transparent @max-5xl/page:not-disabled:hover:bg-hover @max-5xl/page:aria-expanded:bg-hover @max-5xl/page:pressed:bg-pressed @max-5xl/page:demo-hover:bg-hover @max-5xl/page:px-0 @5xl/page:w-56",
    "@max-5xl/page:sr-only",
    "@max-5xl/page:hidden",
  ],
} as const;

/** The command palette's hint: `onOpen` opens the palette, `open` says whether it is. */
export function PaletteHint({
  onOpen,
  open = false,
  from = "3xl",
  keys = paletteKeys(),
  showKeys = true,
}: {
  onOpen: () => void;
  open?: boolean;
  from?: keyof typeof FROM;
  keys?: string;
  /** Its key shown (none under a finger alone). */
  showKeys?: boolean;
}) {
  const [field, words, key] = FROM[from];
  return (
    <button
      type="button"
      data-palette-hint=""
      aria-expanded={open}
      className={cn(
        interactive({ fill: "none" }),
        "relative inline-flex h-bar-field shrink-0 items-center gap-2 rounded-md border border-transparent bg-tint px-2.5 text-body text-muted-foreground transition-colors duration-(--dur-fast) after:absolute after:-inset-x-[calc(var(--spacing-hit)+1px)] after:-inset-y-[calc(max(var(--spacing-hit),(var(--spacing-target)-var(--spacing-bar-field))/2)+1px)] not-disabled:hover:bg-tint-hover not-disabled:hover:text-foreground aria-expanded:bg-tint-hover pressed:bg-tint-pressed demo-hover:bg-tint-hover",
        field,
      )}
      onClick={onOpen}
    >
      <SearchIcon className="size-icon-sm shrink-0" aria-hidden="true" />
      <span className={cn("flex-1 text-left", words)}>Commands…</span>
      {showKeys ? <Kbd className={key}>{keys}</Kbd> : null}
    </button>
  );
}
