// SPDX-License-Identifier: MPL-2.0
// One button with the order of the list shown and its filters, which says in its tooltip what is not as it was at first. Nothing
// where the list has neither.

import { ListFilterIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuLabel,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@ngfxe/ui-kit/components/menu";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";

import { DEFAULT_SORT, SORT_WORDS, sortsAt, type SortBy } from "../../model/files/order";
import { FROM_WORDS, SHOW_PREBUILT } from "../../model/files/words";
import type { Files } from "./useFiles";

/** The order shown, and what is left out, in a few words; empty where the list is as it was at first. */
function changed(f: Files): string {
  const by = sortsAt(f.place).includes(f.sort.by) ? f.sort : DEFAULT_SORT;
  const { name, ways } = SORT_WORDS[by.by];
  return [
    ...(ways === undefined ? [] : [`${name}: ${ways[by.back ? 1 : 0].toLowerCase()}`]),
    ...(f.from === null ? [] : [FROM_WORDS[f.from]]),
    ...(f.marked && !f.prebuilt ? ["Without pre-built content"] : []),
  ].join(" · ");
}

export function ViewMenu({ f }: { f: Files }) {
  const sorts = f.tools;
  if (!sorts && !f.marked) return null;
  const note = changed(f);
  const name = sorts ? "Sort and filter" : "Filter";
  const offered = sortsAt(f.place);
  const by = offered.includes(f.sort.by) ? f.sort.by : DEFAULT_SORT.by;
  return (
    <Menu>
      <Tip tip={name} note={note === "" ? undefined : note}>
        <MenuTrigger>
          <Button
            variant="ghost"
            size="icon-sm"
            pull={sorts ? "end" : "none"}
            aria-label={name}
            aria-description={note === "" ? undefined : note}
            disabled={!f.ready}
            data-view-menu={note === "" ? "" : "changed"}
          >
            <ListFilterIcon className={note === "" ? undefined : "text-primary"} />
          </Button>
        </MenuTrigger>
      </Tip>
      <MenuContent title={name}>
        {sorts ? (
          <>
            <MenuLabel>Sort by</MenuLabel>
            <MenuRadioGroup
              value={by}
              onValueChange={(v) => {
                f.sortBy(v as SortBy);
              }}
            >
              {offered.map((s) => {
                const { name: words, ways } = SORT_WORDS[s];
                return (
                  <MenuRadioItem key={s} value={s}>
                    <span className="min-w-0 flex-1">
                      {words}
                      {s !== by || ways === undefined ? null : (
                        <span className="text-muted-foreground"> {ways[f.sort.back ? 1 : 0].toLowerCase()}</span>
                      )}
                    </span>
                  </MenuRadioItem>
                );
              })}
            </MenuRadioGroup>
          </>
        ) : null}
        {f.filters.length === 0 ? null : (
          <>
            <MenuSeparator />
            <MenuLabel>Show only</MenuLabel>
            {f.filters.map((from) => (
              <MenuCheckboxItem
                key={from}
                checked={f.from === from}
                onSelect={() => {
                  f.setFrom(f.from === from ? null : from);
                }}
              >
                {FROM_WORDS[from]}
              </MenuCheckboxItem>
            ))}
          </>
        )}
        {f.marked ? (
          <>
            {sorts ? <MenuSeparator /> : null}
            <MenuCheckboxItem
              checked={f.prebuilt}
              data-show-prebuilt=""
              onSelect={() => {
                f.showPrebuilt(!f.prebuilt);
              }}
            >
              {SHOW_PREBUILT}
            </MenuCheckboxItem>
          </>
        ) : null}
      </MenuContent>
    </Menu>
  );
}
