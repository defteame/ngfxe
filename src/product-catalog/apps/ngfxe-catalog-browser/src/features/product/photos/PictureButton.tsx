// SPDX-License-Identifier: MPL-2.0
// A picture on the pictures' ground that opens the viewer; its size is the caller's.

import type { ReactNode } from "react";

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { cn } from "@ngfxe/ui-kit/utils";

import { type Picture, pictureWords } from "../../../model/account.ts";
import { PictureImage } from "./PictureImage.tsx";

export function PictureButton({
  picture,
  onOpen,
  className,
}: {
  picture: Picture;
  onOpen: (picture: Picture) => void;
  className?: string;
}): ReactNode {
  return (
    <button
      type="button"
      data-picture={picture.file}
      aria-label={`See it larger: ${pictureWords(picture)}`}
      onClick={() => onOpen(picture)}
      className={cn(
        interactive({ focus: "outside", icon: "none" }),
        "block shrink-0 cursor-zoom-in overflow-hidden rounded-md border bg-catalog-picture p-0.5 transition-colors duration-(--dur-fast) hover:border-edge-hover",
        className,
      )}
    >
      <PictureImage picture={picture} alt="" />
    </button>
  );
}
