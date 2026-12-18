// SPDX-License-Identifier: MPL-2.0
// What a new phone is made from, once at the top of its dialog (`./NewPhoneDialog.tsx`): its model and flash image (the
// factory's spelling of its build, a non-reference variant with its mark, the revision, what a model of two flash
// memories brought, and the size, its NAND's with it).

import { keepDesignators } from "@ngfxe/ui-kit/components/designators";
import { formatBytes, formatSize } from "@ngfxe/ui-kit/format";
import { cn } from "@ngfxe/ui-kit/utils";
import { memoriesOf, withMedia } from "../../model/library/images";
import { firmwareOf, modelName } from "../../model/library/models";
import { trialWords } from "../../model/library/variants";
import { useApp } from "../../store/context";
import { imageOf } from "../../store/phones";
import { imageSize } from "../../store/premade";

/** The new phone's model by name and its firmware as its pages spell it (a non-reference variant marked untested). */
function useNewPhoneIdentity(): { model: string; firmware: string } {
  const image = useApp((s) => imageOf(s, s.flow.image));
  const product = useApp((s) => s.flow.product ?? "");
  const own = useApp((st) => (image ? firmwareOf(st.support, image.build, image.firmware) : ""));
  const firmware = image?.variant ? `${own} · ${image.variant.name} (${trialWords(image.variant.trial)})` : own;
  return { model: image ? modelName(image.model, image.product) : product, firmware };
}

/** The flash image a new phone is made from, in a line: *V 06.34 · HWID 0100 · 16.8 MB*, a model of two flash memories
 *  saying what came (*V 05.50 · HWID 0660 · NOR and NAND · 25.4 MB*); none before it is known. */
export function MadeFrom({ className }: { className?: string }) {
  const image = useApp((s) => imageOf(s, s.flow.image));
  const size = useApp((s) => (image ? withMedia(imageSize(s, image), image) : 0));
  const { firmware } = useNewPhoneIdentity();
  if (!image) return null;
  const memories = memoriesOf(image);
  return (
    <span className={cn("text-body text-muted-foreground", className)} data-made-from="">
      {keepDesignators(
        `${firmware}${image.revision !== "" ? ` · ${image.revision}` : ""}${memories !== null ? ` · ${memories}` : ""}`,
      )}
      {" · "}
      <span title={formatBytes(size)}>{formatSize(size)}</span>
    </span>
  );
}
