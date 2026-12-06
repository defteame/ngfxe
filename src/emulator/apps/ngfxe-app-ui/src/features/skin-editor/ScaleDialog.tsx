// SPDX-License-Identifier: MPL-2.0
// The scale tool's question: two points of the picture measured, how many millimetres of the phone lie between them —
// the view's `scale` set from it (picture pixels a millimetre: the pixels between them over the millimetres typed, to
// hundredths), one step.

import { useId, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Input } from "@ngfxe/ui-kit/components/form";
import { FormField } from "@ngfxe/ui-kit/components/form-field";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { setField } from "../../model/skin-edit/document";
import { docNow, useSessionStore } from "./session";
import { roundHundredths } from "../../shared/lib/round";

/** The millimetres typed, more than 0 (to hundredths), or null. */
function millimetres(t: string): number | null {
  const n = Number(t.trim());
  return t.trim() !== "" && Number.isFinite(n) && n > 0 && n < 65_536 ? roundHundredths(n) : null;
}

/** The question for `px` pixels measured. */
export function ScaleDialog({ px, onClose }: { px: number; onClose: () => void }) {
  const session = useSessionStore();
  const [text, setText] = useState("");
  const id = useId();
  const whole = Math.max(1, Math.round(px));
  const mm = millimetres(text);
  return (
    <Dialog
      open
      onClose={onClose}
      title="The view's scale"
      description={`The points are ${String(whole)} px apart in the picture. How far apart are they on the phone?`}
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" form={`${id}-f`} disabled={mm === null}>
            Set the scale
          </Button>
        </>
      }
    >
      <form
        id={`${id}-f`}
        onSubmit={(e) => {
          e.preventDefault();
          if (mm === null) return;
          const st = session.getState();
          const at = ["looks", st.view.look, "views", st.view.view, "scale"];
          st.change(setField(docNow(st), at, Math.round((px / mm) * 100) / 100), { label: "Set the scale" });
          onClose();
        }}
      >
        <FormField
          label="Distance (mm)"
          error={text !== "" && mm === null ? "A number above 0, e.g. 42.5." : undefined}
        >
          <Input
            id={`${id}-mm`}
            inputMode="decimal"
            mono
            value={text}
            onChange={(e) => {
              setText(e.target.value);
            }}
          />
        </FormField>
      </form>
    </Dialog>
  );
}
