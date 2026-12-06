// SPDX-License-Identifier: MPL-2.0
// The dither's developer controls, a group of the Developer section (`../../developer/DeveloperSwitch.tsx`,
// `../sections/DeveloperTab.tsx`): the amount (0 % none, 100 % the default, up to 200 %), the kind
// (`../../../model/screen/ditherSettings.ts`, the default first) with a line on what it is good for, and Reset. What
// they set is kept per browser and is on the stage while the developer options are shown (`../stage/Stage.tsx`,
// `ditherTiles.ts`).
//
// Two switches to judge it by eye (a dither moves a pixel by one to five levels, which nobody sees): Exaggerate ×20
// (the dither drawn twenty times stronger) and Banding test strip (a smooth ramp of the stage's colours behind the
// phone, whose bands come and go with the kind and amount). Both for looking only: never kept, off again when the
// options are hidden, and nothing on the stage while off. Reset (`./DitherReset.tsx`, in the group's head) resets the
// dither setting alone.

import { useId } from "react";

import { RowHead, ToggleRow } from "@ngfxe/ui-kit/components/form-row";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { PercentSlider } from "@ngfxe/ui-kit/components/slider";
import { useApp, useAppStore } from "../../../store/context";
import {
  DITHER_EXAGGERATION,
  DITHER_KINDS,
  DITHER_MAX,
  DITHER_STEP,
  DITHER_WORDS,
  type DitherKind,
} from "../../../model/screen/ditherSettings";

/** The dither's controls: amount, kind and what it is good for, and the two switches to judge it by eye. */
export function DitherControls() {
  const store = useAppStore();
  const dither = useApp((s) => s.dither);
  const exaggerated = useApp((s) => s.ditherExaggerated);
  const strip = useApp((s) => s.bandingStrip);
  const id = useId();
  const act = store.getState;
  const off = dither.kind === "none";
  return (
    <div className="flex flex-col gap-4" data-dither-controls="">
      <PercentSlider
        id={`${id}-amount`}
        label="Dither amount"
        value={dither.amount}
        max={DITHER_MAX}
        step={DITHER_STEP}
        disabled={off}
        onCommit={(v) => {
          act().setDither({ amount: v });
        }}
      />
      <div className="flex flex-col gap-1.5">
        <RowHead label="Dither kind" htmlFor={`${id}-kind`} />
        <NativeSelect
          id={`${id}-kind`}
          name="dither_kind"
          width="full"
          aria-describedby={`${id}-line`}
          value={dither.kind}
          onChange={(e) => {
            act().setDither({ kind: e.target.value as DitherKind });
          }}
        >
          {DITHER_KINDS.map((k) => (
            <NativeSelectOption key={k} value={k}>
              {DITHER_WORDS[k].name}
            </NativeSelectOption>
          ))}
        </NativeSelect>
        <span id={`${id}-line`} className="text-note text-muted-foreground" data-dither-line="">
          {DITHER_WORDS[dither.kind].line}
        </span>
      </div>
      <div className="flex flex-col gap-2">
        <div data-dither-look="exaggerate">
          <ToggleRow
            checked={exaggerated}
            disabled={off}
            note="Not kept."
            onCheckedChange={(v) => {
              act().setDitherExaggerated(v);
            }}
          >
            {`Exaggerate ×${String(DITHER_EXAGGERATION)}`}
          </ToggleRow>
        </div>
        <div data-dither-look="strip">
          <ToggleRow
            checked={strip}
            note="Not kept."
            onCheckedChange={(v) => {
              act().setBandingStrip(v);
            }}
          >
            Banding test strip
          </ToggleRow>
        </div>
      </div>
    </div>
  );
}
