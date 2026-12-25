// SPDX-License-Identifier: MPL-2.0
// A phone's picture fitted to a tile by the phone's frame in it (a view's `frame`, in picture pixels): the frame
// centred in the tile, as large as the tile allows less an inset, and what lies outside it (a cutout's transparent
// room, a wider picture's other half) cut by the tile, so a picture wider or taller than its phone shows the phone
// whole and as large as the next. Without a frame, or for a picture with no size of its own (an SVG drawing without
// one), the whole picture, contained. Shown once its size is known (given, or read as it loads), never first at
// another. The tile is the caller's: a positioned box of `width` × `height` CSS pixels, its overflow hidden. Home's
// phone cards and the Skins page's tiles draw their pictures with it.

import { useCallback, useState, type CSSProperties } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

/** The picture: `url` its address, `frame` where the phone stands in it (none: the whole picture), `size` its size in
 *  pixels where known before it loads, `scale` the part of that size the file at `url` has (a small copy: every place
 *  is still given in the whole picture's pixels), `inset` the room kept round the phone, CSS pixels; `screen` a box in
 *  the picture drawn beneath it where its display is (a cutout's screen cut through: the phone off), in `ground` (CSS;
 *  a colour display's near black by default); `lazy` loaded only near the window; `onError` when it cannot be had. */
export function FramedPicture({
  url,
  frame,
  width,
  height,
  size,
  scale = 1,
  inset = 3,
  screen,
  ground,
  lazy = false,
  onError,
}: {
  url: string;
  frame: readonly [number, number, number, number] | null;
  width: number;
  height: number;
  size?: readonly [number, number];
  scale?: number;
  inset?: number;
  screen?: readonly [number, number, number, number] | undefined;
  ground?: string | undefined;
  lazy?: boolean;
  onError?: () => void;
}) {
  // the picture's own size, given or once read (by its address, so another picture reads its own)
  const [natural, setNatural] = useState<{ url: string; w: number; h: number } | null>(null);
  const known =
    size !== undefined
      ? { w: size[0], h: size[1] }
      : natural !== null && natural.url === url
        ? { w: natural.w / scale, h: natural.h / scale }
        : null;
  const framed = frame !== null && (known === null || (known.w > 0 && known.h > 0));
  let place: CSSProperties | null = null;
  let dark: CSSProperties | null = null;
  if (frame !== null && known !== null && known.w > 0 && known.h > 0) {
    const [fx, fy, fw, fh] = frame;
    const k = Math.min((width - 2 * inset) / Math.max(fw, 1), (height - 2 * inset) / Math.max(fh, 1));
    const left = (width - fw * k) / 2 - fx * k;
    const top = (height - fh * k) / 2 - fy * k;
    place = { width: known.w * k, height: known.h * k, left, top };
    if (screen !== undefined) {
      const [dx, dy, dw, dh] = screen;
      dark = { left: left + dx * k, top: top + dy * k, width: dw * k, height: dh * k, backgroundColor: ground };
    }
  }
  // a tile that goes before its picture is in gives the load up (an element merely taken out goes on loading), so what
  // opens next, a phone, has the connection to itself
  const held = useCallback(
    (img: HTMLImageElement) => {
      if (!img.hasAttribute("src")) img.src = url;
      return () => {
        if (!img.complete) img.removeAttribute("src");
      };
    },
    [url],
  );
  const picture = (
    <img
      key={url}
      ref={held}
      src={url}
      alt=""
      draggable={false}
      loading={lazy ? "lazy" : undefined}
      decoding="async"
      data-frame={frame === null ? undefined : frame.join(",")}
      className={cn(
        "absolute select-none",
        framed ? "max-w-none" : "inset-0 size-full object-contain p-0.5",
        // not placed yet: over the whole tile, so one loaded lazily is asked for as the tile comes into view
        framed && place === null && "invisible inset-0 size-full",
      )}
      style={place ?? undefined}
      onLoad={(e) => {
        const i = e.currentTarget;
        setNatural({ url, w: i.naturalWidth, h: i.naturalHeight });
      }}
      onError={onError}
    />
  );
  return dark === null ? (
    picture
  ) : (
    <>
      <div className="absolute bg-[#0b0c0e]" style={dark} />
      {picture}
    </>
  );
}
