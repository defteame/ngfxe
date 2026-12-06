// SPDX-License-Identifier: MPL-2.0
// A row's caption (`./kinds.ts`'s `markShown`): a lock and "Can't change later", the restart glyph and "On restart", or
// the warning dot and "Waiting for restart".

import { LockIcon, RotateCwIcon } from "lucide-react";

import { Caption } from "@ngfxe/ui-kit/components/form-row";
import { itemOf } from "../../store/phones";
import { MARK_WORDS, markShown, type ConfigMode } from "./kinds";

/** The caption of option `id` in `mode` (`waiting`: its change waits for the restart), or null. */
export function KindCaption({ id, mode, waiting = false }: { id: string; mode: ConfigMode; waiting?: boolean }) {
  const item = itemOf(id);
  const mark = item ? markShown(item.kind, mode, waiting) : null;
  if (mark === null) return null;
  const words = MARK_WORDS[mark];
  return mark === "waiting" ? (
    <Caption dot tone="warning" data-mark={mark}>
      {words}
    </Caption>
  ) : (
    <Caption icon={mark === "fixed" ? <LockIcon /> : <RotateCwIcon />} data-mark={mark}>
      {words}
    </Caption>
  );
}

export function hasCaption(id: string, mode: ConfigMode, waiting = false): boolean {
  const item = itemOf(id);
  return item !== undefined && markShown(item.kind, mode, waiting) !== null;
}
