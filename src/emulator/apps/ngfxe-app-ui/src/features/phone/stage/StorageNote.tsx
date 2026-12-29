// SPDX-License-Identifier: MPL-2.0
// Over a phone that is starting while the browser's database answers nothing (`storageSilent`): its files may never
// come, so what helps is said (`../../chrome/StorageSilent.tsx`). Gone once an answer comes, or the phone runs.

import type { RefObject } from "react";

import { useApp } from "../../../store/context";
import { STORAGE_SILENT } from "../../../model/status/storageWords";
import { StageNote } from "./StageNote";

/** The phone cannot start for now: the browser's database is silent. */
export function useStorageSilent(): boolean {
  return useApp((s) => s.storageSilent && s.phone?.state === "opening");
}

/** The note over the phone (`box`: the phone's box, which it is drawn in). */
export function StorageNote({ box }: { box: RefObject<HTMLElement | null> }) {
  return (
    <StageNote box={box} variant="warning" data-storage-silent="">
      <span className="text-pretty">{STORAGE_SILENT}</span>
    </StageNote>
  );
}
