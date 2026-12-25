// SPDX-License-Identifier: MPL-2.0
// *Memory card…* of a phone with a slot for one: the card in it, taken out or saved as an image, and the cards that can go
// in: a new one, empty or with the person's files or a folder on it, one from a card's image, the one taken out before. What is on
// the card is in *Phone content*. The phone's battery lies over the card, so a running phone is switched off and on again, and
// the dialog says so first. No card is lost unasked: the one that was in is kept to be put back, and where that takes the place of
// one taken out before, the person is asked.

import { FilesIcon, FolderIcon, HardDriveDownloadIcon, Undo2Icon } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { ChoiceRow } from "@ngfxe/ui-kit/components/choice-row";
import { Callout, Spinner } from "@ngfxe/ui-kit/components/form";
import { FormField } from "@ngfxe/ui-kit/components/form-field";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import type { CardFrom, CardSlot } from "../../core/types";
import { CARD_MB, cardFiles, cardSize, losesCard } from "../../model/files/memoryCard";
import { CARD_TITLE } from "../../model/files/words";
import { hostCan } from "../../store/can";
import { useApp, useAppStore } from "../../store/context";
import { cardOf } from "../../store/phones";
import { MemoryCardIcon } from "../../shared/picture/cardIcon";

/** What the person chose: a card to put in, or to take the card out. */
type Chosen = CardFrom | "take-out";

/** The cards that can go in, each a row: the one from a card's image (its size its own), then the new ones, of the size
 *  chosen above them. */
type Choice = { from: CardFrom; icon: ReactNode; title: string; line: string; asks: boolean };

const IMAGE: Choice = {
  from: "image",
  icon: <HardDriveDownloadIcon />,
  title: "Card image",
  line: "The image of a real card, as a card reader makes it",
  asks: true,
};

const NEW: Choice[] = [
  { from: "empty", icon: <MemoryCardIcon />, title: "Empty card", line: "", asks: false },
  {
    from: "files",
    icon: <FilesIcon />,
    title: "Card with files",
    line: "Pictures, tones and others you choose",
    asks: true,
  },
  { from: "folder", icon: <FolderIcon />, title: "Card with a folder", line: "All its files and folders", asks: true },
];

function MemoryCard({ phone, open, onClose }: { phone: string; open: boolean; onClose: () => void }) {
  const store = useAppStore();
  const card = useApp((s) => cardOf(s, phone));
  const runs = useApp((s) => s.phone?.key === phone);
  const asks = useApp((s) => hostCan(s, "host_dialogs"));
  const busy = useApp((s) => s.cardBusy);
  const wrong = useApp((s) => s.cardWrong);
  // the running phone is not off yet: it writes to its memory (once it is, the page says so over the phone)
  const waits = useApp((s) => (s.phone?.off === true ? null : s.cardDoing));
  const slot: CardSlot = card?.card_slot ?? {};
  const [mb, setMb] = useState(CARD_MB[0] ?? 32);
  const [question, setQuestion] = useState<Chosen | null>(null);
  const size = useId();
  const files = useRef<HTMLInputElement>(null);
  const folder = useRef<HTMLInputElement>(null);
  const image = useRef<HTMLInputElement>(null);
  const act = store.getState;

  const insert = (from: CardFrom, given: File[] = []) => {
    void act().insertCard(phone, { from, mb, files: cardFiles(from, given) }, losesCard(from, slot));
  };
  /** Does what was chosen, every question answered. */
  const go = (chosen: Chosen) => {
    setQuestion(null);
    if (chosen === "take-out") {
      void act().takeOutCard(phone, losesCard(null, slot));
      return;
    }
    const input = { empty: null, out: null, files, folder, image }[chosen];
    // the host's own dialog where it has one
    if (asks || input === null) insert(chosen);
    else input.current?.click();
  };
  const choose = (chosen: Chosen) => {
    if (losesCard(chosen === "take-out" ? null : chosen, slot)) setQuestion(chosen);
    else go(chosen);
  };
  const picked = (from: CardFrom) => (e: { target: HTMLInputElement }) => {
    const given = Array.from(e.target.files ?? []);
    e.target.value = "";
    if (given.length > 0) insert(from, given);
  };

  if (question !== null) {
    return (
      <Dialog
        open={open}
        onClose={onClose}
        title="Delete the card taken out before?"
        description={`The memory card that is in is kept, to be put back. It takes the place of the one taken out before (${cardSize(slot.out)}), which is deleted with everything on it.`}
        footer={
          <>
            <Button
              variant="outline"
              onClick={() => {
                setQuestion(null);
              }}
            >
              Cancel
            </Button>
            <Button
              variant="destructive"
              data-card-replace=""
              onClick={() => {
                go(question);
              }}
            >
              Delete it
            </Button>
          </>
        }
      />
    );
  }
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={CARD_TITLE}
      description={
        runs
          ? "The card is under the phone's battery: the phone is switched off and on again when you change it."
          : "The phone has the card when it next starts."
      }
      footer={
        <Button variant="outline" onClick={onClose}>
          Close
        </Button>
      }
    >
      <div className="flex flex-col gap-5" data-memory-card="">
        {wrong === null ? null : (
          <Callout variant="destructive" role="alert">
            {wrong}
          </Callout>
        )}
        {waits === null || !runs ? null : (
          <Callout variant="primary" icon={<Spinner />} role="status" data-card-waits="">
            {waits}
          </Callout>
        )}
        <section className="flex flex-col gap-2" aria-label="The card in the phone">
          <p className="text-body font-strong" data-card-in={slot.card ?? ""}>
            {slot.card === undefined ? "No card in the phone" : `${cardSize(slot.card)} card in the phone`}
          </p>
          {slot.card === undefined ? null : (
            <div className="flex flex-wrap gap-2">
              <Button
                variant="secondary"
                size="sm"
                disabled={busy}
                data-card-save=""
                onClick={() => {
                  void act().saveCard(phone);
                }}
              >
                {asks ? "Save card image…" : "Save card image"}
              </Button>
              <Button
                variant="secondary"
                size="sm"
                disabled={busy}
                data-card-out=""
                onClick={() => {
                  choose("take-out");
                }}
              >
                Take out
              </Button>
            </div>
          )}
        </section>
        <section className="flex flex-col gap-2" aria-label="Insert card">
          <p className="text-body font-strong">{slot.card === undefined ? "Insert card" : "Insert another card"}</p>
          {slot.out === undefined ? null : (
            <ChoiceRow
              icon={<Undo2Icon />}
              title={`The ${cardSize(slot.out)} card taken out`}
              disabled={busy}
              data-card-from="out"
              onClick={() => {
                choose("out");
              }}
            />
          )}
          {/* a card's image has its own size: before the size of a new one */}
          <ChoiceRow
            icon={IMAGE.icon}
            title={`${IMAGE.title}…`}
            description={IMAGE.line}
            disabled={busy}
            data-card-from={IMAGE.from}
            onClick={() => {
              choose(IMAGE.from);
            }}
          />
          <FormField label="Size of a new card" id={size}>
            <NativeSelect
              width="field"
              value={String(mb)}
              disabled={busy}
              onChange={(e) => {
                setMb(Number(e.target.value));
              }}
            >
              {CARD_MB.map((n) => (
                <NativeSelectOption key={n} value={String(n)}>
                  {n} MB
                </NativeSelectOption>
              ))}
            </NativeSelect>
          </FormField>
          {NEW.map((c) => (
            <ChoiceRow
              key={c.from}
              icon={c.icon}
              title={c.asks ? `${c.title}…` : c.title}
              {...(c.line === "" ? {} : { description: c.line })}
              disabled={busy}
              data-card-from={c.from}
              onClick={() => {
                choose(c.from);
              }}
            />
          ))}
        </section>
        <input
          ref={files}
          type="file"
          multiple
          hidden
          tabIndex={-1}
          aria-label="Files for the card"
          onChange={picked("files")}
        />
        <input
          ref={folder}
          type="file"
          hidden
          tabIndex={-1}
          aria-label="A folder for the card"
          {...{ webkitdirectory: "" }}
          onChange={picked("folder")}
        />
        <input ref={image} type="file" hidden tabIndex={-1} aria-label="A card's image" onChange={picked("image")} />
      </div>
    </Dialog>
  );
}

/** The dialog, made anew each time it opens, and kept while it closes with its own motion. */
export function MemoryCardDialog() {
  const store = useAppStore();
  const open = useApp((s) => s.cardOpen);
  const [last, setLast] = useState<{ phone: string; turn: number; open: boolean } | null>(null);
  if (open !== null && last?.open !== true) setLast({ phone: open, turn: (last?.turn ?? 0) + 1, open: true });
  if (open === null && last?.open === true) setLast({ ...last, open: false });
  if (last === null) return null;
  return (
    <MemoryCard
      key={last.turn}
      phone={last.phone}
      open={open !== null}
      onClose={() => {
        store.getState().showCard(null);
      }}
    />
  );
}
