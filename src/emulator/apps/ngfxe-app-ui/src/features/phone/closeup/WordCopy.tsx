// SPDX-License-Identifier: MPL-2.0
// A key of an upright page with the word the phone's display shows for it (`./words.ts`): the word as the display has it
// now, in the middle of the key, on its own ground; no word, no ground. Looked at a few times a second while the page is
// shown, and drawn only when it changed.

import { useEffect, useRef } from "react";

import type { Box } from "../../../model/skin/scene";
import { fittedMultiple } from "../face/ScreenCopy";
import { usePhoneUi } from "../PhoneUi";
import { wordIn } from "./words";

/** How often a word is looked at, ms. */
const LOOK_MS = 160;
/** The most a word is drawn larger than on the display at one CSS pixel a pixel. */
const MOST = 1.15;

export function WordCopy({
  part,
  display,
  w,
  h,
  dpr,
}: {
  /** The word's part of the display, and the display's size, its own pixels. */
  part: Box;
  display: { w: number; h: number };
  /** The key's size, CSS pixels. */
  w: number;
  h: number;
  dpr: number;
}) {
  const { canvas } = usePhoneUi();
  const own = useRef<HTMLCanvasElement>(null);
  const { x, y, w: pw, h: ph } = part;
  useEffect(() => {
    const c = own.current;
    const g = c?.getContext("2d") ?? null;
    const small = document.createElement("canvas");
    small.width = pw;
    small.height = ph;
    const s = small.getContext("2d", { willReadFrequently: true });
    // the word at the whole multiple above its size on the key, drawn nearest to nearest, then fitted
    const big = document.createElement("canvas");
    const b = big.getContext("2d");
    if (c === null || g === null || s === null || b === null) return;
    let last: string | null = null;
    const look = () => {
      if (document.hidden || canvas.width === 0) return;
      const k = canvas.width / display.w;
      try {
        s.imageSmoothingEnabled = k > 1;
        s.drawImage(canvas, x * k, y * k, pw * k, ph * k, 0, 0, pw, ph);
        const word = wordIn(s.getImageData(0, 0, pw, ph).data, pw, ph);
        // the same picture is not drawn again: its word's box, its ground and its sum
        const sum = word === null ? "" : JSON.stringify([word, summed(s.getImageData(0, 0, pw, ph).data)]);
        if (sum === last) return;
        last = sum;
        c.parentElement?.toggleAttribute("data-empty", word === null);
        g.clearRect(0, 0, c.width, c.height);
        if (word === null) return;
        g.fillStyle = `#${word.ground.map((v) => v.toString(16).padStart(2, "0")).join("")}`;
        g.fillRect(0, 0, c.width, c.height);
        const { ink } = word;
        const z = Math.min(MOST, (w - 8) / ink.w, (h - 8) / ink.h) * dpr;
        const [tw, th] = [ink.w * z, ink.h * z];
        const n = fittedMultiple(ink.w, ink.h, tw, th);
        big.width = ink.w * n;
        big.height = ink.h * n;
        b.imageSmoothingEnabled = false;
        b.drawImage(small, ink.x, ink.y, ink.w, ink.h, 0, 0, big.width, big.height);
        g.imageSmoothingEnabled = true;
        g.imageSmoothingQuality = "high";
        g.drawImage(big, Math.round((c.width - tw) / 2), Math.round((c.height - th) / 2), tw, th);
      } catch {
        // a canvas the core has not drawn on yet: looked at again
      }
    };
    look();
    const t = setInterval(look, LOOK_MS);
    return () => {
      clearInterval(t);
    };
  }, [canvas, x, y, pw, ph, display.w, w, h, dpr]);
  return (
    <canvas
      ref={own}
      width={Math.round(w * dpr)}
      height={Math.round(h * dpr)}
      style={{ position: "absolute", inset: 0, width: "100%", height: "100%", borderRadius: "inherit" }}
      aria-hidden="true"
    />
  );
}

/** A sum of a picture's bytes, enough to tell one word from another. */
function summed(px: Uint8ClampedArray): number {
  let n = 0;
  for (let i = 0; i < px.length; i += 4) n = (Math.imul(n, 31) + (px[i] ?? 0) + 7 * (px[i + 2] ?? 0)) | 0;
  return n;
}
