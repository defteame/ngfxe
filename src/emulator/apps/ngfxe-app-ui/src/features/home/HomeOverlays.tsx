// SPDX-License-Identifier: MPL-2.0
// Home's and a model page's sheets and questions: the new phone dialog (`../new-phone/NewPhoneDialog.tsx`), a phone's
// Configure (`../configuration/ConfigForm.tsx`, with Save) and Snapshots (`./SnapshotList.tsx`), on the kit's sheet
// parts; the questions a card's menu asks (Rename, Duplicate, Reset to factory state, Delete, a flash image's Delete, a
// download's Remove, replacing the person's own image with the registry's); and on the running phone Stop's dialog
// (`./StopAsk.tsx`) and Restart now's confirmation.

import { useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@ngfxe/ui-kit/components/dialog";
import { Input } from "@ngfxe/ui-kit/components/form";
import { FormField } from "@ngfxe/ui-kit/components/form-field";
import { Sheet, SheetBody, SheetContent, SheetFooter, SheetHeader, SheetTitle } from "@ngfxe/ui-kit/components/sheet";
import { focusRoom } from "@ngfxe/ui-kit/focus-room";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import { ConfigForm } from "../configuration";
import { NewPhoneDialog } from "../new-phone";
import type { DspMode } from "../../core/types";
import { DEFAULT_DSP } from "../../model/options/dsp";
import { checkOptions } from "../../model/options/options";
import { trialWords } from "../../model/library/variants";
import { useApp, useAppStore } from "../../store/context";
import { cardOf, imageOf, phoneFirmware } from "../../store/phones";
import { panelOf } from "../../store/store";
import { SnapshotList } from "./SnapshotList";
import { Confirm } from "./Confirm";

/** The most characters a phone instance's name takes. */
const NAME_MAX = 80;

/** A phone's configuration, kept on Save. */
function ConfigureSheet() {
  const store = useAppStore();
  const sheet = useApp((s) => (s.sheet?.kind === "configure" ? s.sheet : null));
  const card = useApp((s) => cardOf(s, sheet?.key ?? null));
  // the image it was made from: its variant, where not the reference one
  const variant = useApp((s) => imageOf(s, card?.image ?? null)?.variant);
  const firmware = useApp((s) => (card ? phoneFirmware(s, card) : ""));
  const panel = useApp((s) => panelOf(s.library, sheet?.key ?? null));
  const draft = useApp((s) => s.draft);
  const [name, setName] = useState("");
  const [dsp, setDsp] = useState<DspMode>(DEFAULT_DSP);
  // the phone opened (not each change of its card): its name and DSP to edit
  const [seen, setSeen] = useState<string | null>(null);
  if (card && card.key !== seen) {
    setSeen(card.key);
    setName(card.name);
    setDsp(card.lle ? "lle" : "hle");
  }
  // closed: the keyboard back on the card's menu button (`useOpenerFocus`)
  const giveBack = useOpenerFocus(sheet !== null);
  const act = store.getState;
  const wrong = checkOptions(draft);
  return (
    <Sheet
      open={sheet !== null}
      onOpenChange={(o) => {
        if (!o) act().openSheet(null);
      }}
    >
      <SheetContent className="w-[min(40rem,calc(100%-1rem))]" aria-describedby={undefined} onCloseAutoFocus={giveBack}>
        <SheetHeader>
          <SheetTitle className="break-words">Configure {card?.name ?? ""}</SheetTitle>
        </SheetHeader>
        {/* a control the keyboard focuses at its edge is scrolled clear of it, its ring whole */}
        <SheetBody {...focusRoom}>
          {card ? (
            <ConfigForm
              mode="stopped"
              value={draft}
              onChange={(p) => {
                act().setDraft(p);
              }}
              dsp={dsp}
              onDsp={setDsp}
              face={panel?.face ?? null}
              name={{ value: name, onChange: setName }}
              fixed={{
                model: card.model,
                revision: card.revision,
                // a non-reference variant, marked untested
                firmware: variant ? `${firmware} · ${variant.name} (${trialWords(variant.trial)})` : firmware,
              }}
              image={card.image}
              card={
                card.card_slot === undefined
                  ? undefined
                  : {
                      kind: "kept",
                      slot: card.card_slot,
                      onChange: () => {
                        act().showCard(card.key);
                      },
                    }
              }
            />
          ) : null}
        </SheetBody>
        {/* Cancel and Save a pair, one row on a phone too; while Save waits, its reason takes a row of its own */}
        <SheetFooter pair={wrong === null}>
          {/* why Save waits, in sight */}
          {wrong !== null ? (
            <p className="mr-auto min-w-0 text-note text-muted-foreground" data-save-why="">
              {wrong}
            </p>
          ) : null}
          <Button
            variant="outline"
            onClick={() => {
              act().openSheet(null);
            }}
          >
            Cancel
          </Button>
          <Button
            disabled={card === undefined || wrong !== null || name.trim() === ""}
            onClick={() => {
              if (!card) return;
              if (name.trim() !== card.name) act().renamePhone(card.key, name);
              act().saveConfig(card.key, act().draft, dsp);
            }}
          >
            Save
          </Button>
        </SheetFooter>
      </SheetContent>
    </Sheet>
  );
}

/** A phone's snapshots, to start from. */
function SnapshotsSheet() {
  const store = useAppStore();
  const sheet = useApp((s) => (s.sheet?.kind === "snapshots" ? s.sheet : null));
  const card = useApp((s) => cardOf(s, sheet?.key ?? null));
  const giveBack = useOpenerFocus(sheet !== null);
  return (
    <Sheet
      open={sheet !== null}
      onOpenChange={(o) => {
        if (!o) store.getState().openSheet(null);
      }}
    >
      <SheetContent className="w-[min(30rem,calc(100%-1rem))]" aria-describedby={undefined} onCloseAutoFocus={giveBack}>
        <SheetHeader>
          <SheetTitle className="break-words">Snapshots of {card?.name ?? ""}</SheetTitle>
        </SheetHeader>
        <SheetBody className="flex flex-col">
          {sheet ? <SnapshotList phone={sheet.key} running={false} /> : null}
        </SheetBody>
      </SheetContent>
    </Sheet>
  );
}

/** A name asked for (Rename, Duplicate). */
function NameAsk() {
  const store = useAppStore();
  const ask = useApp((s) => (s.ask?.kind === "rename" || s.ask?.kind === "duplicate" ? s.ask : null));
  const card = useApp((s) => cardOf(s, ask?.key ?? null));
  const [name, setName] = useState("");
  // the question asked (each anew): its name to edit
  const [seen, setSeen] = useState<object | null>(null);
  if (ask && card && ask !== seen) {
    setSeen(ask);
    setName(ask.kind === "rename" ? card.name : `Copy of ${card.name}`);
  }
  const giveBack = useOpenerFocus(ask !== null);
  const act = store.getState;
  const dup = ask?.kind === "duplicate";
  return (
    <Dialog
      open={ask !== null}
      onOpenChange={(o) => {
        if (!o) act().openAsk(null);
      }}
    >
      <DialogContent {...(dup ? {} : { "aria-describedby": undefined })} onCloseAutoFocus={giveBack}>
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            if (!ask || name.trim() === "") return;
            if (dup) void act().duplicatePhone(ask.key, name);
            else act().renamePhone(ask.key, name);
          }}
        >
          <DialogHeader>
            <DialogTitle>{dup ? `Duplicate ${card?.name ?? ""}` : `Rename ${card?.name ?? ""}`}</DialogTitle>
            {dup ? <DialogDescription>Copies its memory, configuration and snapshots.</DialogDescription> : null}
          </DialogHeader>
          {/* the limit said once the name reaches it: nothing past it is taken */}
          <FormField
            label="Name"
            help={name.length >= NAME_MAX ? `${String(NAME_MAX)} characters at most.` : undefined}
          >
            <Input
              autoFocus
              maxLength={NAME_MAX}
              value={name}
              onChange={(e) => {
                setName(e.target.value);
              }}
            />
          </FormField>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                act().openAsk(null);
              }}
            >
              Cancel
            </Button>
            <Button type="submit" disabled={name.trim() === ""}>
              {dup ? "Duplicate" : "Rename"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Home's sheets and questions (and the running phone's Stop question). */
export function HomeOverlays() {
  return (
    <>
      <NewPhoneDialog />
      <ConfigureSheet />
      <SnapshotsSheet />
      <NameAsk />
      <Confirm />
    </>
  );
}
