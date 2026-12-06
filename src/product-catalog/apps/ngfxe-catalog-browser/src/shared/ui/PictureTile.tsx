// SPDX-License-Identifier: MPL-2.0
// A picture on the pictures' ground, sized by its parent: the image scaled to fit, its white meeting the ground. With
// none, the stage's surface and a phone's outline.

import { SmartphoneIcon } from "lucide-react";
import type { CSSProperties, ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

export function PictureTile({
  src,
  alt,
  width,
  height,
  lead = false,
  eager = false,
  className,
  style,
}: {
  /** The picture's address; null for none. */
  src: string | null;
  alt: string;
  /** Its own size, which keeps its room while it loads. */
  width?: number | undefined;
  height?: number | undefined;
  /** The page's lead picture: fetched first, never deferred. */
  lead?: boolean;
  /** Fetched at once: a list that draws only the rows near its view (an image deferred in a scroller would wait
   *  until it is in sight). */
  eager?: boolean;
  className?: string;
  style?: CSSProperties;
}): ReactNode {
  if (src === null) {
    return (
      <span
        aria-hidden="true"
        data-picture="none"
        className={cn("grid place-items-center rounded-md bg-muted text-muted-foreground", className)}
        style={style}
      >
        <SmartphoneIcon className="size-icon" strokeWidth={1.25} />
      </span>
    );
  }
  return (
    <span
      data-picture=""
      className={cn("block overflow-hidden rounded-md bg-catalog-picture", className)}
      style={style}
    >
      <img
        src={src}
        alt={alt}
        width={width}
        height={height}
        loading={lead || eager ? "eager" : "lazy"}
        {...(lead ? { fetchPriority: "high" as const } : {})}
        decoding="async"
        className="size-full object-contain mix-blend-multiply"
      />
    </span>
  );
}
