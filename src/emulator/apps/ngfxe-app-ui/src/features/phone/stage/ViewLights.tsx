// SPDX-License-Identifier: MPL-2.0
// A view's lights on the phone's picture (the skin's emitters): each place showing a face light (a grip) drawn as a
// soft glow in the light's colour, its opacity the light's level. Two layers: the glow, inside the picture's box above
// the picture and screen and below the hotspots (its spread the emitter's `glow`), with the place itself beneath it in
// the light's colour, opaque, so a lit place reads lit on a dark casing in either mode; and the bloom, beneath the
// picture, outside its clip and wider, as a grip's light spills sideways.
//
// Each place is a `<canvas>` over the box its blur reaches (`../../../model/lights/glowBox.ts`), a few pixels per
// deviation, stretched to that box (a picture-sized layer per light was nine times larger on a phone's window). The
// outline is drawn once in the light's colour and blurred (a canvas shadow), again only when the colour changes; each
// report writes the opacity, nothing rendered by React. Painted with the picture, no layer of its own (a layer there
// made the hotspots above it layers too).
//
// Shown on every stage: the lights are the phone's state, like the screen's dimming. As played (a report's peak for a
// frame, then its level), steady under `prefers-reduced-motion` (`../../../model/lights/lights.ts`).

import { Fragment, useLayoutEffect, useMemo, useRef } from "react";

import type { Face, SkinLight, SkinOutline, SkinView } from "../../../core/types";
import { membersOf, type LightsHub } from "../../../model/lights/lights";
import { glowDensity, glowRegion, outlineBox, type Box } from "../../../model/lights/glowBox";
import type { Place } from "../../../model/lights/places";
import styles from "../face/Face.module.css";
import { OutlineShape } from "./OutlineShape";
import { useGlows } from "./useGlows";

const NONE: SkinLight[] = [];

/** How strong the bloom is beside the glow, and how much wider it spreads. */
const BLOOM_GAIN = 0.55;
const BLOOM_SPREAD = 3;

interface ViewLightsProps {
  face: Face;
  view: SkinView;
  hub: LightsHub;
  layer: "glow" | "bloom";
  /** The part of the picture the box shows, picture pixels: `[x0, y0, x1, y1]`. */
  src: [number, number, number, number];
  width: number;
  height: number;
  /** Where the box is in its parent, CSS pixels (the bloom's: the picture's place on the stage). */
  at?: { left: number; top: number } | undefined;
}

/** A place's drawing: its outline, blur (picture pixels), the region drawn and backing pixels per picture pixel. */
interface Drawing {
  outline: SkinOutline;
  blur: number;
  region: Box;
  density: number;
}

/** An outline as a canvas path, picture pixels: the path the skin crate drew. */
function pathOf(o: SkinOutline): Path2D {
  return new Path2D(o.d);
}

/** The glow drawn on `c` in `colour`: the outline at the drawing's density, blurred, by laying the shape off the canvas
 *  and offsetting its shadow back onto it (a shadow's offset and blur are canvas pixels whatever the transform; its
 *  blur is twice the Gaussian's deviation). */
function paint(c: HTMLCanvasElement, d: Drawing, colour: string): void {
  // a canvas kept in the page's memory, painted with what is beneath it (one held by the graphics process was a layer
  // of its own, and made the hotspots above it layers too)
  const ctx = typeof Path2D === "function" ? c.getContext("2d", { willReadFrequently: true }) : null;
  if (!ctx) return;
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(0, 0, c.width, c.height);
  const away = c.width + Math.ceil(8 * d.blur * d.density) + 8;
  ctx.shadowColor = colour;
  ctx.shadowBlur = 2 * d.blur * d.density;
  ctx.shadowOffsetX = away;
  ctx.shadowOffsetY = 0;
  ctx.setTransform(d.density, 0, 0, d.density, -d.region[0] * d.density - away, -d.region[1] * d.density);
  ctx.fillStyle = colour;
  ctx.fill(pathOf(d.outline));
}

/** A view's lights; nothing where the view places none. */
export function ViewLights({ face, view, hub, layer, src, width, height, at }: ViewLightsProps) {
  const els = useRef<(HTMLCanvasElement | null)[]>([]);
  // the lit places themselves (the glow layer's alone)
  const cores = useRef<(SVGSVGElement | null)[]>([]);
  // the colour each place's canvas holds ("": none drawn yet)
  const drawn = useRef<string[]>([]);
  // the places naming a face light (a package fitting several boards may name a group one board lacks: nothing is drawn
  // there)
  const shown = useMemo(
    () => (view.lights ?? NONE).filter((p) => membersOf(face.lights, p.light).length > 0),
    [view, face],
  );
  // each glows in its lights' colour at their level
  const places = useMemo<Place[]>(() => shown.map((p) => ({ light: p.light })), [shown]);
  const [x0, y0, x1, y1] = src;
  const kx = width / Math.max(x1 - x0, 1);
  const ky = height / Math.max(y1 - y0, 1);
  const spread = layer === "bloom" ? BLOOM_SPREAD : 1;
  const drawings = useMemo<Drawing[]>(
    () =>
      shown.map((p) => {
        const blur = Math.max(1, p.glow * spread) / 2;
        return { outline: p.outline, blur, region: glowRegion(p.outline, blur), density: glowDensity(blur, kx) };
      }),
    [shown, spread, kx],
  );

  const gain = layer === "bloom" ? BLOOM_GAIN : 1;
  useGlows(face, places, hub, (k, g, opacity) => {
    const el = els.current[k];
    const d = drawings[k];
    if (!el || !d) return;
    const o = (opacity * gain).toFixed(3);
    if (el.style.opacity !== o) el.style.opacity = o;
    const colour = `rgb(${g.rgb[0]} ${g.rgb[1]} ${g.rgb[2]})`;
    const core = cores.current[k];
    if (core) {
      if (core.style.opacity !== o) core.style.opacity = o;
      if (g.level > 0 && core.dataset.colour !== colour) {
        core.dataset.colour = colour;
        core.style.fill = colour;
      }
    }
    if (g.level > 0 && drawn.current[k] !== colour) {
      drawn.current[k] = colour;
      el.dataset.colour = colour;
      paint(el, d, colour);
    }
  });
  // a new size or drawing: each canvas sized afresh (which clears it) and redrawn in its colour
  useLayoutEffect(() => {
    drawings.forEach((d, k) => {
      const el = els.current[k];
      const colour = drawn.current[k];
      if (el && colour) paint(el, d, colour);
    });
  }, [drawings]);

  if (places.length === 0) return null;
  return (
    <>
      {places.map((p, k) => {
        const d = drawings[k];
        if (!d) return null;
        const [rx0, ry0, rx1, ry1] = d.region;
        const [ox0, oy0, ox1, oy1] = outlineBox(d.outline);
        const core =
          layer === "glow" ? (
            <svg
              ref={(el) => {
                cores.current[k] = el;
              }}
              className={styles.lightCore}
              viewBox={`${String(ox0)} ${String(oy0)} ${String(ox1 - ox0)} ${String(oy1 - oy0)}`}
              preserveAspectRatio="none"
              style={{
                opacity: 0,
                left: `${(ox0 - x0) * kx}px`,
                top: `${(oy0 - y0) * ky}px`,
                width: `${(ox1 - ox0) * kx}px`,
                height: `${(oy1 - oy0) * ky}px`,
              }}
              data-light-core={p.light}
              aria-hidden="true"
            >
              <OutlineShape outline={d.outline} />
            </svg>
          ) : null;
        return (
          <Fragment key={`${p.light}-${k}`}>
            <canvas
              ref={(el) => {
                els.current[k] = el;
              }}
              className={layer === "bloom" ? styles.lightBloom : styles.lightGlow}
              width={Math.max(1, Math.ceil((rx1 - rx0) * d.density))}
              height={Math.max(1, Math.ceil((ry1 - ry0) * d.density))}
              style={{
                opacity: 0,
                left: `${(rx0 - x0) * kx + (at?.left ?? 0)}px`,
                top: `${(ry0 - y0) * ky + (at?.top ?? 0)}px`,
                width: `${(rx1 - rx0) * kx}px`,
                height: `${(ry1 - ry0) * ky}px`,
              }}
              data-light={p.light}
              aria-hidden="true"
            />
            {core}
          </Fragment>
        );
      })}
    </>
  );
}
