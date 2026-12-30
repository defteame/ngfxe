// SPDX-License-Identifier: MPL-2.0
// A model page's flash image uploader: one dashed row taking a dropped image file (a drop anywhere on the page goes by
// what it holds) or one chosen with *Choose a file…*, and a line on what an image is. What comes in lands in the list
// above as *Imported*, in sight and lit a moment (`./Images.tsx`); a file that is no image of this model says why here.

import { UploadIcon } from "lucide-react";

import type { Nand } from "@ngfxe/core";
import { Button } from "@ngfxe/ui-kit/components/button";
import { keepDesignators } from "@ngfxe/ui-kit/components/designators";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import type { ImageCard } from "../../core/types";
import { secondMemory, whyNot } from "../../model/library/families";
import { leftOutLines } from "../../model/library/importWords";
import { filesDrop, refusalWords } from "../../model/library/words";
import { useApp, useAppStore, usePicks } from "../../store/context";

const NO_IMAGES: ImageCard[] = [];

/** What the last import says here: each file that is no image of `product` (no phone runs it, or it is another
 *  model's), a line each, and the files left out, a line for each reason. */
function useUploadWords(product: string): string[] {
  const last = useApp((s) => s.lastImport);
  const images = useApp((s) => s.library?.images ?? NO_IMAGES);
  const families = useApp((s) => s.families);
  const family = useApp((s) => s.family);
  if (last === null) return [];
  const name = (i: ImageCard) => i.key.split(/[\\/]/).pop() ?? i.key;
  const lines: string[] = [];
  for (const k of last.added) {
    const i = images.find((x) => x.key === k);
    if (!i) continue;
    const why = whyNot(i, { families, family });
    if (why !== null) lines.push(`${name(i)}: ${refusalWords(why, i.refusal)}`);
    else if (i.product !== product) lines.push(`${name(i)} is for the ${i.model}.`);
  }
  lines.push(...leftOutLines(last.report.left_out).lines);
  return lines;
}

/** Whether the last import here brought an image of `product` with no medium kept beside it (`ImportReport.media`: the
 *  6230's NAND, the 9500's disk): one of its two flash memories alone. */
function useOneOfTwo(product: string): boolean {
  const last = useApp((s) => s.lastImport);
  const images = useApp((s) => s.library?.images ?? NO_IMAGES);
  if (last === null || (last.report.media ?? 0) > 0) return false;
  return last.added.some((k) => images.find((i) => i.key === k)?.product === product);
}

/** The line on what a flash image of a model of two flash memories is (`secondMemory`): both of them, as an import keeps
 *  them when its two files come together (and as the last one here did); after one that brought the NOR alone, what that
 *  leaves out, and how to keep it (both files added again: the image already here takes its NAND). */
const MEMORIES: Readonly<Record<Nand, { both: string; one: string }>> = {
  gallery: {
    both: "Both of its flash memories: the NOR, and the NAND with the Gallery.",
    one: "One of its two flash memories, the NOR. The Gallery is in the other, the NAND, so it starts empty. To keep the Gallery, add both files together.",
  },
  system: {
    both: "Both of its flash memories: the NOR, and the NAND with its software and your files.",
    one: "One of its two flash memories, the NOR. The phone doesn't start without the other, the NAND, which has its software and your files. Add both files together.",
  },
};

/** The uploader for model `product`. */
export function Upload({ product }: { product: string }) {
  const store = useAppStore();
  const picks = usePicks();
  const scanning = useApp((s) => s.scanning);
  const words = useUploadWords(product);
  const oneOfTwo = useOneOfTwo(product);
  const second = secondMemory(product);
  return (
    <div className="flex flex-col gap-2" data-upload="">
      <div
        className="flex min-h-16 flex-wrap items-center gap-x-3 gap-y-2 rounded-lg border bg-tint px-4 py-3"
        data-drop-zone=""
      >
        {/* the icon beside the first line, the button wrapping under the words on a narrow row */}
        <span className="inline-flex items-start gap-3 text-body text-muted-foreground">
          <span
            className="flex h-(--text-body--line-height) w-icon shrink-0 items-center justify-center"
            aria-hidden="true"
          >
            {/* while files are read a ring in the icon's box: the button beside it stays as wide as it is */}
            {scanning ? <Spinner /> : <UploadIcon className="size-icon" />}
          </span>
          {filesDrop() ? "Drop a flash image here, or" : "A flash image on this device"}
        </span>
        {picks ? (
          <Button
            variant="outline"
            aria-busy={scanning || undefined}
            onClick={() => {
              store.getState().pick("images");
            }}
          >
            Choose a file…
          </Button>
        ) : null}
      </div>
      <p className="text-note text-muted-foreground" data-upload-line="">
        {/* a model of two flash memories has its second, the NAND, in a file of its own */}
        {second === null ? "The phone's whole flash memory, in one file." : MEMORIES[second][oneOfTwo ? "one" : "both"]}
      </p>
      {words.map((l) => (
        <p key={l} className="text-note text-destructive" role="alert" data-upload-problem="">
          {keepDesignators(l)}
        </p>
      ))}
    </div>
  );
}
