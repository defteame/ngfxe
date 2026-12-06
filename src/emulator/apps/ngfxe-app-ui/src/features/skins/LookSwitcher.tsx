// SPDX-License-Identifier: MPL-2.0
// A skin's looks as chips that choose which one its card's tile shows: a radio group (one tab stop, the arrow keys
// move the choice and the focus with it, Home and End its ends), each chip its look's dot and name in the buttons' type,
// edged as a field is (3:1), the one shown marked (the selection's tint and edge, its words a step stronger). A choice
// of the card's only: nothing is saved, nothing changes on a phone. Each chip at the small control's height, its hit
// area a finger's 44 px where one can touch; a name too long for the card cut short in its chip, whole in its tooltip
// and its accessible name. A skin of one look shows its one chip, chosen, as a card of many shows the one its tile
// shows.

import type { KeyboardEvent } from "react";
import { useRef } from "react";

import type { SkinEntry } from "@ngfxe/core";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { cn } from "@ngfxe/ui-kit/utils";

import { lookWords } from "../../model/skin/library";
import { LookSwatch } from "./LookSwatch";

/** The switcher: `looks` the skin's, `shown` the id of the one the tile shows, `onShow` its choice;
 *  `label` names the group (`Looks of …`). */
export function LookSwitcher({
  looks,
  shown,
  onShow,
  label,
  packageTitle,
}: {
  looks: readonly SkinEntry[];
  shown: string;
  onShow: (id: string) => void;
  label: string;
  packageTitle: string;
}) {
  const group = useRef<HTMLDivElement>(null);
  const move = (e: KeyboardEvent<HTMLButtonElement>, at: number) => {
    const n = looks.length;
    const to =
      e.key === "ArrowRight" || e.key === "ArrowDown"
        ? (at + 1) % n
        : e.key === "ArrowLeft" || e.key === "ArrowUp"
          ? (at - 1 + n) % n
          : e.key === "Home"
            ? 0
            : e.key === "End"
              ? n - 1
              : null;
    if (to === null) return;
    e.preventDefault();
    const look = looks[to];
    if (look === undefined) return;
    onShow(look.id);
    group.current?.querySelectorAll<HTMLButtonElement>('[role="radio"]')[to]?.focus();
  };
  return (
    <div ref={group} role="radiogroup" aria-label={label} className="flex min-w-0 flex-wrap gap-1.5" data-skin-looks="">
      {looks.map((l, i) => {
        const on = l.id === shown;
        const name = lookWords(l, packageTitle);
        return (
          <button
            key={l.id}
            type="button"
            role="radio"
            aria-checked={on}
            tabIndex={on ? 0 : -1}
            title={name}
            data-look={l.id}
            onClick={() => {
              onShow(l.id);
            }}
            onKeyDown={(e) => {
              move(e, i);
            }}
            className={cn(
              interactive({ hit: true, fill: "quiet" }),
              // its hit band from outside its edge, a finger's 44 px whole
              "inline-flex h-control-sm max-w-full min-w-0 items-center gap-1.5 rounded-md border px-2.5 text-body font-control whitespace-nowrap transition-colors duration-(--dur-fast) select-none after:-m-px",
              on
                ? "border-selected-border bg-selected font-strong text-foreground"
                : "border-input text-muted-foreground not-disabled:hover:border-muted-foreground not-disabled:hover:text-foreground",
            )}
          >
            <LookSwatch swatch={l.swatch} />
            <span className="truncate">{name}</span>
          </button>
        );
      })}
    </div>
  );
}
