// SPDX-License-Identifier: MPL-2.0
// The browser's storage answers nothing (`../../model/status/storageWords.ts`), so that what waits for it may stand for
// good: said in place of the starting page's words (`../../app/Starting.tsx`), on Home (`../home/Home.tsx`) and over a
// phone that is starting (`../phone/stage/StorageNote.tsx`). Of a phone that runs a toast says it
// (`../../app/Toasts.tsx`).

import { Callout } from "@ngfxe/ui-kit/components/form";

import { STORAGE_SILENT } from "../../model/status/storageWords";

export function StorageSilent() {
  return (
    <Callout variant="warning" role="status" data-storage-silent="">
      <span className="text-pretty">{STORAGE_SILENT}</span>
    </Callout>
  );
}
