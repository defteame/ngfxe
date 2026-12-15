// SPDX-License-Identifier: MPL-2.0
// The keypad light on a phone's picture: while the phone's keypad light is on, its keys glow a little, as a backlight
// under a keymat lights it. One layer over the picture and below the hotspots, in picture pixels, clipped to the
// keymat's key outlines (KEYMAT: soft keys, navigation key, call keys, figures; never an edge key), stroked thinly
// (`seamOf`) so one key's regions show as one. Blended as a colour dodge, so each key brightens through its own colour
// without washing white. Filled with the keypad light's colour (the face's, else a warm white) dimmed to KEYPAD_LIFT,
// its opacity the light's level by the lights' shared curve (`shown`): a hint, as a backlight shows on a press photo
// lit by day.
//
// Written as reports come (`./useGlows.ts`): as played, or steady under `prefers-reduced-motion`; no React render per
// report. Its layer is the keymat's box alone, never the picture's whole box.

import { useId, useMemo, useRef } from "react";

import type { Face, SkinView } from "../../../core/types";
import { membersOf, type LightsHub } from "../../../model/lights/lights";
import { outlineBox, unionBox } from "../../../model/lights/glowBox";
import type { Place } from "../../../model/lights/places";
import styles from "../face/Face.module.css";
import { useGlows } from "./useGlows";
import { OutlineShape } from "./OutlineShape";

/** The keypad light's colour where the face's records give none: a warm white (sRGB). */
export const KEYPAD_WARM_WHITE: [number, number, number] = [255, 236, 214];

/** How far the keys brighten at full level: the dodge fill's share of the colour (a key's colour times 1 / (1 − this)
 *  at most, about a seventh brighter: a dark keymat plainly lit, a light one's figures kept). */
export const KEYPAD_LIFT = 0.12;

/** The keys a keymat's backlight lights, by name (edge keys such as power, volume and push-to-talk are not on the
 *  keymat). */
const KEYMAT: ReadonlySet<string> = new Set([
  "lsk",
  "rsk",
  "up",
  "down",
  "left",
  "right",
  "select",
  "send",
  "end",
  "0",
  "1",
  "2",
  "3",
  "4",
  "5",
  "6",
  "7",
  "8",
  "9",
  "*",
  "#",
]);

/** The stroke closing the seams between one key's regions, picture pixels: 6 on a picture 1,240 long, in proportion on
 *  a larger one (its spill past a key's edge falls on the dark dividers, which a dodge leaves dark). */
export function seamOf(view: SkinView): number {
  return Math.max(6, Math.round((60 * Math.max(view.size[0], view.size[1])) / 1240) / 10);
}

/** The face's keypad light's name (`ngfxe_desc::light::KEYPAD`). */
export const KEYPAD = "keypad";

interface KeypadLightProps {
  face: Face;
  view: SkinView;
  hub: LightsHub;
  /** The part of the picture the box shows, picture pixels: `[x0, y0, x1, y1]`. */
  src: [number, number, number, number];
  width: number;
  height: number;
}

/** The view's keys the keypad light lights: its outlined KEYMAT keys. */
export function keypadKeys(face: Face, view: SkinView): SkinView["keys"] {
  return view.keys.filter((k) => KEYMAT.has(face.names[k.key] ?? ""));
}

/** The keypad light on the picture; nothing where the face has no keypad light or the view outlines no key it lights.
 */
export function KeypadLight({ face, view, hub, src, width, height }: KeypadLightProps) {
  const id = useId().replace(/:/g, "");
  const el = useRef<SVGSVGElement | null>(null);
  const keys = useMemo(() => keypadKeys(face, view), [face, view]);
  const lit = membersOf(face.lights, KEYPAD).length > 0 && keys.length > 0;
  const places = useMemo<Place[]>(() => (lit ? [{ light: KEYPAD, rgb: KEYPAD_WARM_WHITE }] : []), [lit]);
  useGlows(face, places, hub, (_, g, opacity) => {
    const svg = el.current;
    if (!svg) return;
    const o = opacity.toFixed(3);
    if (svg.style.opacity !== o) svg.style.opacity = o;
    const [r, gr, b] = g.rgb.map((c) => Math.round(c * KEYPAD_LIFT));
    const fill = `rgb(${r} ${gr} ${b})`;
    if (g.level > 0 && svg.style.fill !== fill) svg.style.fill = fill;
  });
  if (!lit) return null;
  const [x0, y0, x1, y1] = src;
  const kx = width / Math.max(x1 - x0, 1);
  const ky = height / Math.max(y1 - y0, 1);
  const mask = `${id}-keys`;
  const seam = seamOf(view);
  // the keymat's box: its keys' outlines and half their stroke, on whole picture pixels
  const [bx0, by0, bx1, by1] = unionBox(keys.map((k) => outlineBox(k.outline))) ?? [x0, y0, x1, y1];
  const pad = seam / 2 + 1;
  const [mx0, my0, mx1, my1] = [
    Math.floor(bx0 - pad),
    Math.floor(by0 - pad),
    Math.ceil(bx1 + pad),
    Math.ceil(by1 + pad),
  ];
  return (
    <svg
      ref={el}
      className={styles.keypadLight}
      viewBox={`${mx0} ${my0} ${mx1 - mx0} ${my1 - my0}`}
      preserveAspectRatio="none"
      width={(mx1 - mx0) * kx}
      height={(my1 - my0) * ky}
      style={{ opacity: 0, left: `${(mx0 - x0) * kx}px`, top: `${(my0 - y0) * ky}px` }}
      data-light={KEYPAD}
      aria-hidden="true"
    >
      <mask id={mask} maskUnits="userSpaceOnUse" x={mx0} y={my0} width={mx1 - mx0} height={my1 - my0}>
        <g fill="#fff" stroke="#fff" strokeWidth={seam} strokeLinejoin="round">
          {keys.map((k) => (
            <OutlineShape key={k.key} outline={k.outline} />
          ))}
        </g>
      </mask>
      <rect x={mx0} y={my0} width={mx1 - mx0} height={my1 - my0} mask={`url(#${mask})`} />
    </svg>
  );
}
