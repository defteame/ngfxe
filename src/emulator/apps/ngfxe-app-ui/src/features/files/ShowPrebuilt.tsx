// SPDX-License-Identifier: MPL-2.0
// The filter of what came with the phone under the kinds, where every figure follows it. In a list it is in the view's menu
// (`./ViewMenu.tsx`): one choice for all of them while the browser is open.

import { useId } from "react";

import { Label } from "@ngfxe/ui-kit/components/form";
import { Switch } from "@ngfxe/ui-kit/components/switch";

import { SHOW_PREBUILT } from "../../model/files/words";
import type { Files } from "./useFiles";

export function ShowPrebuilt({ f }: { f: Files }) {
  const id = useId();
  if (!f.marked) return null;
  return (
    <div className="flex items-center justify-end gap-2.5" data-show-prebuilt={f.prebuilt ? "on" : "off"}>
      <Label size="note" htmlFor={id}>
        {SHOW_PREBUILT}
      </Label>
      <Switch id={id} checked={f.prebuilt} onCheckedChange={f.showPrebuilt} />
    </div>
  );
}
