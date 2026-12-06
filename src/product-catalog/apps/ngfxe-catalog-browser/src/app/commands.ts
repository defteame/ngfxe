// SPDX-License-Identifier: MPL-2.0
// The app's commands, as the palette offers them (the kit's command service): the pages, each with its g-key; the
// search; the filters shown or hidden; the comparison emptied. Each runs from the context of the moment it runs.

import { type Registration, createCommandService } from "@ngfxe/ui-kit/registry";

import { href } from "../model/routes.ts";

export type Placement = "palette";
export type Heading = "Pages" | "List" | "Comparison";

/** The palette's headings, in order. */
export const HEADINGS: readonly Heading[] = ["Pages", "List", "Comparison"];

/** What the commands act on. */
export interface Context {
  go: (to: string) => void;
  search: () => void;
  /** What the filters command does now; null where the page has none. */
  filters: "show" | "hide" | null;
  toggleFilters: () => void;
  /** How many product types are in the comparison. */
  compared: number;
  clearCompare: () => void;
}

/** The pages `g` then a letter goes to. */
export const GO = [
  { letter: "o", words: "Overview", to: () => href.overview() },
  { letter: "p", words: "Products", to: () => href.products() },
  { letter: "h", words: "Hardware", to: () => href.hardware() },
  { letter: "c", words: "Compare", to: () => href.compare() },
  { letter: "s", words: "Sources", to: () => href.sources() },
  { letter: "!", words: "Problems", to: () => href.problems() },
] as const;

const REGISTRATIONS: readonly Registration<Context, Placement, Heading>[] = [
  {
    id: "pages",
    menu: "Pages",
    kind: "actions",
    at: ["palette"],
    items: (ctx) =>
      GO.map((g) => ({
        id: `go-${g.words.toLowerCase()}`,
        words: `Go to ${g.words}`,
        shortcut: `G ${g.letter.toUpperCase()}`,
        run: () => ctx.go(g.to()),
      })),
  },
  {
    id: "list",
    menu: "List",
    kind: "actions",
    at: ["palette"],
    items: (ctx) => [
      { id: "search", words: "Search", shortcut: "/", run: ctx.search },
      ...(ctx.filters === null
        ? []
        : [
            {
              id: "filters",
              words: ctx.filters === "show" ? "Show filters" : "Hide filters",
              run: ctx.toggleFilters,
            },
          ]),
    ],
  },
  {
    id: "comparison",
    menu: "Comparison",
    kind: "actions",
    at: ["palette"],
    items: (ctx) =>
      ctx.compared === 0 ? [] : [{ id: "compare-clear", words: "Remove all from comparison", run: ctx.clearCompare }],
  },
];

export const commands = createCommandService<Context, Placement, Heading>([
  { id: "app", registrations: REGISTRATIONS },
]);
