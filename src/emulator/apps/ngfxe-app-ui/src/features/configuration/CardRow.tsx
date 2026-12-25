// SPDX-License-Identifier: MPL-2.0
// The configuration's *Memory card* row, of a phone with a slot for one. A new phone's: the card it starts with, an empty
// one of 32 MB as the 6230 came with by default, a bigger one, one with the person's files on it (the smallest size that
// holds them) or a card's image, or none; the files chosen said under it, how many and how large, or the image's name.
// A phone that exists: the card in its slot, and *Change…* to put another in or take it out (*Memory card…*); where the
// card is, under them.

import { useRef } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";

import type { CardSlot } from "../../core/types";
import { CARD_MB, cardSize, filesSize, type NewCardChoice } from "../../model/files/memoryCard";
import { CARD_PLACE } from "../../model/files/words";

/** The row's state: a new phone's choice, or an existing phone's slot. */
export type CardRowState =
  | {
      kind: "new";
      choice: NewCardChoice;
      /** The files or the image chosen for it, in a browser. */
      files: readonly File[];
      /** The host asks for the files itself, when the phone is made (`host_dialogs`). */
      asks: boolean;
      onChange: (choice: NewCardChoice, files: readonly File[]) => void;
    }
  | { kind: "kept"; slot: CardSlot; onChange: () => void };

export function CardRow({
  state,
  id,
  describedBy,
}: {
  state: CardRowState;
  id: string;
  describedBy?: string | undefined;
}) {
  const files = useRef<HTMLInputElement>(null);
  const image = useRef<HTMLInputElement>(null);
  if (state.kind === "kept") {
    const { slot } = state;
    return (
      <div className="flex flex-col gap-1.5">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1" data-card-row={slot.card ?? "none"}>
          <span className="text-body" id={id}>
            {slot.card === undefined ? "No card in the phone" : `${cardSize(slot.card)} card in the phone`}
          </span>
          <Button variant="secondary" size="sm" aria-describedby={describedBy} onClick={state.onChange}>
            Change…
          </Button>
        </div>
        <p className="text-note text-muted-foreground">{CARD_PLACE}</p>
      </div>
    );
  }
  const picked = (choice: NewCardChoice) => (e: { target: HTMLInputElement }) => {
    const given = Array.from(e.target.files ?? []);
    e.target.value = "";
    if (given.length > 0) state.onChange(choice, given);
  };
  const named =
    state.files.length === 0
      ? null
      : state.choice === "image"
        ? state.files[0]?.name
        : `${String(state.files.length)} ${state.files.length === 1 ? "file" : "files"} · ${filesSize(state.files.reduce((n, f) => n + f.size, 0))}`;
  return (
    <div className="flex flex-col gap-1.5" data-card-row={state.choice}>
      <NativeSelect
        id={id}
        name="memory_card"
        width="field"
        aria-describedby={describedBy}
        value={state.choice}
        onChange={(e) => {
          const choice = e.target.value as NewCardChoice;
          // a choice that takes files asks for them in a browser, at once; the host asks once the phone is made
          if (!state.asks && choice === "files") files.current?.click();
          else if (!state.asks && choice === "image") image.current?.click();
          else state.onChange(choice, []);
        }}
      >
        {CARD_MB.map((mb) => (
          <NativeSelectOption key={mb} value={`empty-${String(mb)}`}>
            Empty card, {mb} MB
          </NativeSelectOption>
        ))}
        <NativeSelectOption value="files">{state.asks ? "Card with files…" : "Card with files"}</NativeSelectOption>
        <NativeSelectOption value="image">{state.asks ? "Card image…" : "Card image"}</NativeSelectOption>
        <NativeSelectOption value="none">None</NativeSelectOption>
      </NativeSelect>
      {named === null ? null : (
        <p className="text-note text-muted-foreground" data-card-files="">
          {named}
        </p>
      )}
      <input
        ref={files}
        type="file"
        multiple
        hidden
        tabIndex={-1}
        aria-label="Files for the new phone's card"
        onChange={picked("files")}
      />
      <input
        ref={image}
        type="file"
        hidden
        tabIndex={-1}
        aria-label="A card's image for the new phone"
        onChange={picked("image")}
      />
    </div>
  );
}
