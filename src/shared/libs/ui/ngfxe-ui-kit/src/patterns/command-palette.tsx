// SPDX-License-Identifier: MPL-2.0
// The command palette: an app's commands from its palette placement (`../registry.ts`), under the menus' headings in
// the app's order. Each row is a command in words that stand alone (`titleOf`), with its icon, its shortcut, and for a
// choice a check on the one in force. While a search is typed the rows are one list, best match first
// (`paletteScore`). A row runs its command by id (`onRun`, from the app's current context) after the palette closes.
// The app decides whether it is open and where the focus goes after (`onCloseAutoFocus`; else back to the control that
// had it). While it fades out it keeps showing its list, whatever the app places then, so "No matches." never flashes
// over a search; the next opening starts afresh with an empty field.

import { CheckIcon } from "lucide-react";
import { useState } from "react";

import {
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandShortcut,
} from "../components/command";
import { titleOf, type Item, type Placed } from "../registry";

interface CommandPaletteProps<M extends string> {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onCloseAutoFocus?: (e: Event) => void;
  /** The palette's placement now. */
  placed: readonly Placed<string, M>[];
  /** Its headings in their order: a registration under none is not shown, nor a heading with no row. */
  headings: readonly M[];
  /** Runs a row's command by its id, the palette closed first. */
  onRun: (id: string) => void;
  /** The dialog's name, for assistive technology. */
  title?: string;
  placeholder?: string;
  /** What it says where nothing matches. */
  empty?: string;
}

/** The words a row is found by, split at whatever is not a letter or a figure. */
const wordsOf = (s: string) =>
  s
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter((w) => w !== "");

/** How well a row matches a search, from 0 (not shown) to a little over 1: each typed word scores 1 where a word of
 *  the row's `words` starts with it, 0.6 where the words contain it elsewhere, 0.3 where a keyword (the heading among
 *  them) starts with or contains it; the row scores 0 if any typed word does, else the mean, a little more where its
 *  words start with the whole search. */
export function paletteScore(search: string, words: string, keywords: readonly string[]): number {
  const typed = wordsOf(search);
  if (typed.length === 0) return 1;
  const own = words.toLowerCase();
  const starts = wordsOf(words);
  const keys = keywords.map((k) => k.toLowerCase());
  let sum = 0;
  for (const t of typed) {
    const score = starts.some((w) => w.startsWith(t))
      ? 1
      : own.includes(t)
        ? 0.6
        : keys.some((k) => k.includes(t))
          ? 0.3
          : 0;
    if (score === 0) return 0;
    sum += score;
  }
  return sum / typed.length + (own.startsWith(search.trim().toLowerCase()) ? 0.05 : 0);
}

/** A row of the palette: its command, its words standing alone, its heading, whether it is the choice in force. */
interface Row {
  i: Item;
  words: string;
  heading: string;
  current: boolean;
}

export function CommandPalette<M extends string>({
  open,
  onOpenChange,
  onCloseAutoFocus,
  placed,
  headings,
  onRun,
  title = "Commands",
  placeholder = "Type a command…",
  empty = "No matches.",
}: CommandPaletteProps<M>) {
  const shown = useListThroughExit(placed, open);
  const [search, setSearch] = useState("");
  // an opening starts afresh; a close keeps the search it had through its fade
  const [wasOpen, setWasOpen] = useState(open);
  if (wasOpen !== open) {
    setWasOpen(open);
    if (open) setSearch("");
  }
  const groups = headings
    .map((heading) => ({
      heading,
      rows: shown
        .filter((g) => g.menu === heading)
        .flatMap((g) =>
          g.items.map((i): Row => ({
            i,
            words: titleOf(g, i),
            heading,
            current: g.kind === "choice" && i.on === true,
          })),
        ),
    }))
    .filter((g) => g.rows.length > 0);
  const byId = new Map(groups.flatMap((g) => g.rows.map((r) => [r.i.id, r] as const)));
  const flat = search.trim() !== "";
  const row = (r: Row) => {
    const Icon = r.i.icon;
    return (
      <CommandItem
        key={r.i.id}
        value={r.i.id}
        keywords={[...(r.i.keywords ?? []), r.heading]}
        disabled={r.i.disabled === true}
        aria-current={r.current ? "true" : undefined}
        onSelect={() => {
          onOpenChange(false);
          onRun(r.i.id);
        }}
      >
        {/* a row with no icon keeps the icon's room, so every row's words start on one edge */}
        {Icon ? <Icon /> : <span aria-hidden="true" className="size-icon-sm shrink-0" />}
        {r.i.disabled === true && r.i.hint !== undefined ? (
          // greyed with its reason in sight, as the menu's row says it (no hover to ask under a finger)
          <span className="flex min-w-0 flex-1 flex-col gap-0.5">
            <span className="wrap-break-word">{r.words}</span>
            <span data-slot="command-item-note" className="text-note wrap-break-word text-muted-foreground">
              {r.i.hint}
            </span>
          </span>
        ) : (
          <span className="min-w-0 flex-1 wrap-break-word">{r.words}</span>
        )}
        {r.current ? <CheckIcon aria-hidden="true" className="size-icon-xs text-primary" /> : null}
        {r.i.shortcut === undefined ? null : <CommandShortcut>{r.i.shortcut}</CommandShortcut>}
      </CommandItem>
    );
  };
  return (
    <CommandDialog
      title={title}
      open={open}
      onOpenChange={onOpenChange}
      {...(onCloseAutoFocus ? { onCloseAutoFocus } : {})}
      filter={(value, typed) => {
        const r = byId.get(value);
        return r === undefined ? 0 : paletteScore(typed, r.words, [...(r.i.keywords ?? []), r.heading]);
      }}
    >
      <CommandInput placeholder={placeholder} value={search} onValueChange={setSearch} />
      <CommandList>
        <CommandEmpty>{empty}</CommandEmpty>
        {flat ? (
          <CommandGroup>{groups.flatMap((g) => g.rows).map(row)}</CommandGroup>
        ) : (
          groups.map((g) => (
            <CommandGroup key={g.heading} heading={g.heading}>
              {g.rows.map(row)}
            </CommandGroup>
          ))
        )}
      </CommandList>
    </CommandDialog>
  );
}

/** The list a palette shows: the placement while it is open, and while it closes the one it had open. */
export function useListThroughExit<T>(placed: readonly T[], open: boolean): readonly T[] {
  const [kept, setKept] = useState(placed);
  if (open && kept !== placed) setKept(placed);
  return open ? placed : kept;
}
