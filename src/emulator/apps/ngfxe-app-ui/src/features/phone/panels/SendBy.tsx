// SPDX-License-Identifier: MPL-2.0
// *Send by*, in the head of the card beside the phone (`InstallPanel.tsx`): the way files go to a phone that takes them
// by more than one, chosen before anything is sent and kept with the phone; under it the person's step before anything
// goes by it (turning infrared on), and before a file is there what it doesn't take: from then on each file's own row
// says it.

import { useId } from "react";

import type { SendWay } from "@ngfxe/core";
import { Label } from "@ngfxe/ui-kit/components/form";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";

import type { ContentView, Via } from "../../../core/types";
import { EACH_OWN, firstWords, stepStands, VIA_WORDS } from "../../../store/content";
import { useAppStore } from "../../../store/context";

export function SendBy({
  ways,
  chosen,
  view,
}: {
  ways: readonly SendWay[];
  chosen: Via | null;
  view: ContentView | null;
}) {
  const store = useAppStore();
  const id = useId();
  const items = view?.items ?? [];
  const way = ways.find((w) => w.via === chosen);
  const before = stepStands(items, chosen, view?.on) ? (way?.before ?? []) : [];
  const others = items.length === 0 ? (way?.others ?? []) : [];
  return (
    <div className="flex shrink-0 flex-col gap-1.5" data-send-by="">
      <div className="flex items-center gap-2">
        <Label size="note" htmlFor={id} className="shrink-0">
          Send by
        </Label>
        <NativeSelect
          id={id}
          wrapperClassName="min-w-0 flex-1"
          value={chosen ?? ""}
          onChange={(e) => {
            store.getState().sendBy(e.target.value === "" ? null : (e.target.value as Via));
          }}
        >
          <NativeSelectOption value="">{EACH_OWN}</NativeSelectOption>
          {ways.map((w) => (
            <NativeSelectOption key={w.via} value={w.via}>
              {VIA_WORDS[w.via]}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      </div>
      {before.length > 0 ? (
        <span className="text-note text-warning" data-send-first="">
          {firstWords(before)}
        </span>
      ) : null}
      {others.map((o) => (
        <span key={o} className="text-note text-muted-foreground" data-send-others="">
          {o}
        </span>
      ))}
    </div>
  );
}
