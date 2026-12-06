// SPDX-License-Identifier: MPL-2.0
// The dither's Reset, in its group's head (`./DitherControls.tsx`): the dither's setting as it comes; the two switches
// to judge it by eye are not kept, so not reset.

import { Button } from "@ngfxe/ui-kit/components/button";
import { useApp, useAppStore } from "../../../store/context";
import { DITHER_DEFAULT, isDefaultDither } from "../../../model/screen/ditherSettings";

export function DitherReset() {
  const store = useAppStore();
  const dither = useApp((s) => s.dither);
  return (
    <Button
      variant="ghost"
      size="sm"
      pull="end"
      disabled={isDefaultDither(dither)}
      aria-label="Reset the dither"
      onClick={() => {
        store.getState().setDither(DITHER_DEFAULT);
      }}
    >
      Reset
    </Button>
  );
}
