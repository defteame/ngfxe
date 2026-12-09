// SPDX-License-Identifier: MPL-2.0
// A picture message's picture: two colours, dark on light as the phones draw it, each of its pixels two of the page's.

import { useEffect, useRef } from "react";

import type { MessagePicture } from "../../core/types";
import { bytesOf } from "../../model/files/personal";

export function BitPicture({ picture }: { picture: MessagePicture }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const { width, height, rows } = picture;
  useEffect(() => {
    const on = canvas.current?.getContext("2d");
    if (!on || width === 0 || height === 0) return;
    const bits = bytesOf(rows);
    const across = Math.ceil(width / 8);
    const data = on.createImageData(width, height);
    for (let y = 0; y < height; y++)
      for (let x = 0; x < width; x++) {
        const dark = ((bits[y * across + (x >> 3)] ?? 0) & (0x80 >> (x & 7))) !== 0;
        data.data.set(dark ? [0, 0, 0, 255] : [255, 255, 255, 255], (y * width + x) * 4);
      }
    on.putImageData(data, 0, 0);
  }, [width, height, rows]);
  return (
    <canvas
      ref={canvas}
      width={width}
      height={height}
      role="img"
      aria-label="The message's picture"
      className="max-w-full rounded-sm"
      style={{ width: width * 2, imageRendering: "pixelated" }}
    />
  );
}
