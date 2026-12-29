// SPDX-License-Identifier: MPL-2.0
// A key held on the picture of a phone's keyboard (`./KeyboardPicture.tsx`), once more over the finger that covers it,
// larger.

import type { CloseUpLayout } from "../../../model/skin/closeUp";
import { shapeBox, type Box } from "../../../model/skin/scene";
import styles from "./CloseUp.module.css";
import type { KeyboardPhoto } from "./photo";

/** The most times larger than on the picture, how wide at most, how far over the key, and from the page's edges, CSS
 *  pixels. */
const LARGER = 2.4;
const WIDE = 104;
const OVER = 26;
const EDGE = 4;

export function PressedCopy({
  layout,
  photo: { view, url },
  at,
  held,
}: {
  layout: CloseUpLayout;
  photo: KeyboardPhoto;
  at: Box;
  held: ReadonlySet<number>;
}) {
  const k = layout.keys.find((o) => o.look === "photo" && held.has(o.key));
  if (k === undefined || url === null) return null;
  const b = shapeBox(k.shape);
  const z = Math.min(LARGER, WIDE / b.w);
  const [w, h] = [b.w * z, b.h * z];
  const [fx, fy, fw, fh] = view.frame;
  const [kx, ky] = [(at.w / fw) * z, (at.h / fh) * z];
  const left = Math.min(layout.w - w - EDGE, Math.max(EDGE, b.x + b.w / 2 - w / 2));
  return (
    <div
      className={styles.copy}
      style={{
        left,
        top: Math.max(EDGE, b.y - h - OVER),
        width: w,
        height: h,
        backgroundImage: `url("${url}")`,
        backgroundSize: `${String(view.size[0] * kx)}px ${String(view.size[1] * ky)}px`,
        backgroundPosition: `${String(-(fx * kx + (b.x - at.x) * z))}px ${String(-(fy * ky + (b.y - at.y) * z))}px`,
      }}
      aria-hidden="true"
    />
  );
}
