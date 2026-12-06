// SPDX-License-Identifier: MPL-2.0
// A product type's picture as an image.

import type { ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

import type { Picture } from "../../../model/account.ts";
import { href } from "../../../model/routes.ts";

/** A picture's URL: its display copy at its version, so it can be cached. */
export const pictureSrc = (p: Picture): string => href.picture(p.file, p.v);

/** A picture's key on the page: its file. */
export const pictureKey = (p: Picture): string => p.file;

/** A picture's display copy, fitted to its box: its white ground multiplied onto the picture ground. */
export function PictureImage({
  picture,
  className,
  large = false,
  lead = false,
  alt,
}: {
  picture: Picture;
  className?: string;
  /** Shown large: fetched at once. */
  large?: boolean;
  /** The page's lead picture: fetched first, at once. */
  lead?: boolean;
  alt: string;
}): ReactNode {
  return (
    <img
      src={pictureSrc(picture)}
      alt={alt}
      draggable={false}
      loading={large || lead ? "eager" : "lazy"}
      {...(lead ? { fetchPriority: "high" as const } : {})}
      decoding="async"
      className={cn("size-full object-contain mix-blend-multiply", className)}
    />
  );
}
