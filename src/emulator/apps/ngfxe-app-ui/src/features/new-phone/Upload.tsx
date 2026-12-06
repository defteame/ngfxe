// SPDX-License-Identifier: MPL-2.0
// A model page's flash image uploader: one dashed row taking a dropped image file (a drop anywhere on the page goes by
// what it holds) or one chosen with *Choose a file…*, and a line on what an image is. What comes in lands in the list
// above as *Imported*, in sight and lit a moment (`./Images.tsx`); a file that is no image of this model says why here.

import { UploadIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import type { ImageCard } from "../../core/types";
import { leftOutWords } from "../../model/library/importWords";
import { refusalWords } from "../../model/library/words";
import { useApp, useAppStore, usePicks } from "../../store/context";

const NO_IMAGES: ImageCard[] = [];

/** What the last import says here: each file that is no image of `product` (no phone runs it, or it is another
 *  model's), and each file left out, a line each. */
function useUploadWords(product: string): string[] {
  const last = useApp((s) => s.lastImport);
  const images = useApp((s) => s.library?.images ?? NO_IMAGES);
  if (last === null) return [];
  const name = (i: ImageCard) => i.key.split(/[\\/]/).pop() ?? i.key;
  const lines: string[] = [];
  for (const k of last.added) {
    const i = images.find((x) => x.key === k);
    if (!i) continue;
    if (i.why != null) lines.push(`${name(i)}: ${refusalWords(i.why, i.refusal)}`);
    else if (i.product !== product) lines.push(`${name(i)} is for the ${i.model}.`);
  }
  for (const l of last.report.left_out) lines.push(leftOutWords(l));
  return lines;
}

/** The uploader for model `product`. */
export function Upload({ product }: { product: string }) {
  const store = useAppStore();
  const picks = usePicks();
  const scanning = useApp((s) => s.scanning);
  const words = useUploadWords(product);
  return (
    <div className="flex flex-col gap-2" data-upload="">
      <div
        className="flex min-h-16 flex-wrap items-center gap-x-3 gap-y-2 rounded-lg border bg-tint px-4 py-3"
        data-drop-zone=""
      >
        {/* the icon beside the first line, the button wrapping under the words on a narrow row */}
        <span className="inline-flex items-start gap-3 text-body text-muted-foreground">
          <span className="flex h-(--text-body--line-height) shrink-0 items-center" aria-hidden="true">
            <UploadIcon className="size-icon" />
          </span>
          Drop a flash image here, or
        </span>
        {picks ? (
          <Button
            variant="outline"
            loading={scanning}
            onClick={() => {
              store.getState().pick("images");
            }}
          >
            Choose a file…
          </Button>
        ) : null}
      </div>
      <p className="text-note text-muted-foreground">The phone&apos;s whole flash memory, in one file.</p>
      {words.map((l) => (
        <p key={l} className="text-note text-destructive" role="alert" data-upload-problem="">
          {l}
        </p>
      ))}
    </div>
  );
}
