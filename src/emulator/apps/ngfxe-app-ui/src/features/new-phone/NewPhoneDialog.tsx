// SPDX-License-Identifier: MPL-2.0
// A new phone's dialog, what *Start* opens wherever a phone is made (a registry image's row, an image file's, a build):
// what it is made from, once at the top; its name; then its Configuration, with *Reset to defaults* and every section
// (`../configuration/ConfigForm.tsx`), each closed with its values in a line and marked where it differs from a new
// phone's defaults (`../../model/options/summary.ts`: the host's defaults, never the options a phone last used); the
// hardware revision, where the firmware runs on more than one, the Phone section's first row. Then Start (the primary
// action, Enter in the name) and Cancel. Its body scrolls with head and buttons in sight. On a phone's window the name
// is not focused (no keyboard comes up unasked): Start is.

import { PlayIcon, RotateCcwIcon } from "lucide-react";
import { useEffect, useId, useMemo, useRef, type ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@ngfxe/ui-kit/components/dialog";
import { Callout, Input } from "@ngfxe/ui-kit/components/form";
import { FormRow, type FormRowIds } from "@ngfxe/ui-kit/components/form-row";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";
import { softKeyboard } from "@ngfxe/ui-kit/env";
import { focusRoom } from "@ngfxe/ui-kit/focus-room";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import { allowedBy, dspOfferOf } from "../../model/library/models";
import { revisionsFor, revisionWords } from "../../model/library/revisions";
import { DEFAULT_DSP } from "../../model/options/dsp";
import { checkOptions } from "../../model/options/options";
import { NEW_CARD_DEFAULT } from "../../model/files/memoryCard";
import { changedSections, newDefaults } from "../../model/options/summary";
import { hostCan } from "../../store/can";
import { useApp, useAppStore } from "../../store/context";
import { forNewPhone, imageOf, revisionsOf } from "../../store/phones";
import { panelOf } from "../../store/store";
import { ConfigForm, useSummaryHost } from "../configuration";
import { MadeFrom } from "./MadeFrom";

/** The most revisions a segmented choice holds; more use a select. */
const SEGMENTS = 3;

/** Why *Reset to defaults* waits: nothing changed from them. */
export const RESET_WHY = "Already the defaults";

/** The hardware revision's choice where the firmware runs on more than one the emulator runs: a few as segments, more
 *  in a select, the chosen one's title under it. */
function useRevision(): { name: string; choice: (row: FormRowIds) => ReactNode } | undefined {
  const store = useAppStore();
  const board = useApp((s) => s.flow.board);
  const img = useApp((s) => imageOf(s, s.flow.image));
  const all = useApp((s) => revisionsOf(s, s.flow.product));
  const support = useApp((s) => s.support);
  const choices = useMemo(() => revisionsFor(img, all, support), [img, all, support]);
  if (choices.length <= 1) return undefined;
  const chosen = choices.find((r) => r.board === board);
  const pick = (b: string) => {
    const act = store.getState();
    act.setFlow({ board: b });
    act.setDraft({ board: b });
  };
  return {
    name: chosen?.name ?? "",
    choice: (row) => (
      <>
        {choices.length > SEGMENTS ? (
          <NativeSelect
            width="field"
            aria-labelledby={row.labelId}
            aria-describedby={row.describedBy}
            value={board ?? ""}
            onChange={(e) => {
              pick(e.target.value);
            }}
          >
            {choices.map((r) => (
              <NativeSelectOption key={r.board} value={r.board}>
                {revisionWords(r)}
              </NativeSelectOption>
            ))}
          </NativeSelect>
        ) : (
          <Segmented
            size="field"
            width="field"
            aria-labelledby={row.labelId}
            aria-describedby={row.describedBy}
            value={board ?? ""}
            onValueChange={pick}
          >
            {choices.map((r) => (
              <SegmentedItem key={r.board} value={r.board} data-board={r.board}>
                {revisionWords(r)}
              </SegmentedItem>
            ))}
          </Segmented>
        )}
        {chosen ? (
          <p className="text-note text-muted-foreground" data-revision-note="">
            {chosen.title}
          </p>
        ) : null}
      </>
    ),
  };
}

/** The new phone's dialog. */
export function NewPhoneDialog() {
  const store = useAppStore();
  const f = useApp((s) => s.flow);
  // closed with no phone started: the keyboard back on the Start that opened it (`useOpenerFocus`)
  const giveBack = useOpenerFocus(f.configuring);
  const draft = useApp((s) => s.draft);
  const image = useApp((s) => imageOf(s, s.flow.image));
  const panel = useApp((s) => panelOf(s.library, s.flow.image));
  const offer = useApp((s) => dspOfferOf(s, s.flow.image));
  const face = panel?.face ?? null;
  const host = useSummaryHost(face);
  const asks = useApp((s) => hostCan(s, "host_dialogs"));
  const revision = useRevision();
  const id = useId();
  const name = useRef<HTMLInputElement>(null);
  const primary = useRef<HTMLButtonElement>(null);
  const failed = useRef<HTMLDivElement>(null);
  const act = store.getState;
  // a new phone's defaults: LLE, the phone's own DSP code (never the page's running module, nor the last phone's),
  // unless the image's build does not offer it (then its first)
  const defaults = { ...newDefaults(face), dsp: allowedBy(offer, DEFAULT_DSP) };
  // the card it starts with too, where it has a slot for one
  const changed =
    changedSections(draft, f.dsp, defaults, host).size > 0 ||
    (panel?.face?.card_slot === true && f.card !== NEW_CARD_DEFAULT);
  const why = f.name.trim() === "" ? "Name needed" : f.image === null ? "No flash image" : checkOptions(draft);
  // a failed start, the dialog open again with it: its words in sight at the body's end
  useEffect(() => {
    if (f.error !== null) failed.current?.scrollIntoView({ block: "nearest" });
  }, [f.error, f.configuring]);
  const start = () => {
    // closed, it still fades with its answers in it: pressed again there, it makes no second phone
    if (why !== null || f.busy || !act().flow.configuring) return;
    void act().createPhone(true);
  };
  return (
    <Dialog
      open={f.configuring}
      onOpenChange={(o) => {
        if (!o) act().closeNew();
      }}
    >
      <DialogContent
        size="form"
        layout="sections"
        grows
        data-new-phone=""
        onCloseAutoFocus={giveBack}
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          // a finger alone: no field focused unasked, so no on-screen keyboard comes up; nor after a failed start,
          // whose words at the body's end the name would scroll away
          if (softKeyboard() || act().flow.error !== null) primary.current?.focus();
          else {
            name.current?.focus();
            name.current?.select();
          }
        }}
      >
        <form
          className="flex min-h-0 flex-1 flex-col"
          onSubmit={(e) => {
            e.preventDefault();
            start();
          }}
        >
          <DialogHeader>
            <DialogTitle>New phone instance</DialogTitle>
            <DialogDescription>
              <MadeFrom />
            </DialogDescription>
          </DialogHeader>
          <DialogBody {...focusRoom} className="@container flex flex-col gap-5" data-new-phone-body="">
            <FormRow label="Name" htmlFor={id}>
              <Input
                ref={name}
                id={id}
                maxLength={80}
                name="new_phone_name"
                value={f.name}
                onChange={(e) => {
                  act().setFlow({ name: e.target.value });
                }}
              />
            </FormRow>
            <div className="flex flex-col gap-2" role="group" aria-labelledby={`${id}-settings`} data-settings="">
              <div className="flex min-h-control-sm flex-wrap items-center justify-between gap-x-4">
                <h3 className="font-heading text-section-title font-semibold" id={`${id}-settings`}>
                  Configuration
                </h3>
                {/* Reset waits with its reason beside it, in sight under a finger too */}
                <span className="-mr-2 ml-auto flex min-w-0 items-center gap-2">
                  {changed ? null : (
                    <span className="text-note text-muted-foreground" id={`${id}-defaults`} data-reset-why="">
                      {RESET_WHY}
                    </span>
                  )}
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={!changed || f.busy}
                    aria-describedby={changed ? undefined : `${id}-defaults`}
                    onClick={() => {
                      act().setDraft(forNewPhone(act(), defaults.options, f.board));
                      act().setFlow({ dsp: defaults.dsp, card: NEW_CARD_DEFAULT, cardFiles: [] });
                    }}
                  >
                    <RotateCcwIcon /> Reset to defaults
                  </Button>
                </span>
              </div>
              <ConfigForm
                mode="new"
                defaults={defaults}
                value={draft}
                onChange={(p) => {
                  act().setDraft(p);
                }}
                dsp={f.dsp}
                onDsp={(d) => {
                  act().setFlow({ dsp: d });
                }}
                face={face}
                image={f.image}
                revision={image ? revision : undefined}
                card={{
                  kind: "new",
                  choice: f.card,
                  files: f.cardFiles,
                  asks,
                  onChange: (card, cardFiles) => {
                    act().setFlow({ card, cardFiles });
                  },
                }}
              />
            </div>
            {f.error !== null ? (
              <div ref={failed}>
                <Callout variant="destructive" role="alert">
                  {f.error}
                </Callout>
              </div>
            ) : null}
          </DialogBody>
          <DialogFooter start={why === null || f.busy ? undefined : why}>
            <Button
              type="button"
              variant="outline"
              disabled={f.busy}
              onClick={() => {
                act().closeNew();
              }}
            >
              Cancel
            </Button>
            <Button ref={primary} type="submit" disabled={why !== null} loading={f.busy} title={why ?? undefined}>
              <PlayIcon /> Start
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
