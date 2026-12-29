// SPDX-License-Identifier: MPL-2.0
// Of a phone that is starting while the browser's database answers nothing (`storageSilent`): its files may never
// come, so what helps is said (`../../chrome/StorageSilent.tsx`). Gone once an answer comes, or the phone runs.

import { useApp } from "../../../store/context";
import { STORAGE_SILENT } from "../../../model/status/storageWords";
import { StageNote } from "./StageNote";

/** The phone cannot start for now: the browser's database is silent. */
export function useStorageSilent(): boolean {
  return useApp((s) => s.storageSilent && s.phone?.state === "opening");
}

export function StorageNote() {
  return (
    <StageNote data-storage-silent="">
      <span className="text-pretty">{STORAGE_SILENT}</span>
    </StageNote>
  );
}
