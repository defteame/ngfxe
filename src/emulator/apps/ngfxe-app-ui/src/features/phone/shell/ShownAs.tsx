// SPDX-License-Identifier: MPL-2.0
// The switch at the end of a computer's status bar for a phone held sideways: whole, or its display large
// (`../closeup/useCloseUp.ts`). The View menu has the same two.

import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";
import type { Arrangement } from "../../../model/skin/closeUp";
import { useApp, useAppStore } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import { BarSep } from "../../chrome";

export function ShownAs({ phone, compact }: { phone: PhoneSession; compact: boolean }) {
  const store = useAppStore();
  const shown = useApp((s) => s.arrangementShown);
  if (shown === null) return null;
  return (
    <>
      <Segmented
        aria-label="Shown as"
        data-shown-as=""
        value={shown === "whole" ? "whole" : "drawn"}
        onValueChange={(v) => {
          store.getState().setArrangement(phone.key, v as Arrangement);
        }}
      >
        <SegmentedItem value="whole">{compact ? "Whole" : "Whole phone"}</SegmentedItem>
        <SegmentedItem value="drawn">{compact ? "Large" : "Large display"}</SegmentedItem>
      </Segmented>
      <BarSep />
    </>
  );
}
