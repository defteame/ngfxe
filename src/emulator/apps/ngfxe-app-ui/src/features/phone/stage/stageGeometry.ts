// SPDX-License-Identifier: MPL-2.0
// Where the stage's layers go: a floor under the phone and, with a lit stage, the light round it. The layers are laid
// out from the scene (`../../../model/skin/scene.ts`), never a presenter's insides: the floor and dither from the
// scene's box (so a far item's floor does not fall where the dither has faded), the halo on the anchor item (its box
// and its main display's centre, so it stays one light round the phone), and with several items a floor shadow under
// each. They follow the phone wherever the stage lays it out. The arithmetic here, CSS pixels in the scene;
// `./Stage.tsx` draws it.
//
// The stage's box is the window's (`stageWindow`): its layers reach far past the phone (the halo nearly a phone's width
// on every side, the lit dither wider still), and a layer is as large as what it paints, in device pixels (nine per CSS
// pixel on a phone). So the stage covers what it shows plus a margin (what a size's ease needs, most where the phone is
// small beside the stage), never past its layers' reach (`stageExtent`); a scroll moves it only near its edge.

import type { Box, Scene } from "../../../model/skin/scene";

/** A point and a size in the scene, CSS pixels. */
export interface Spot {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** The scene's box, its anchor item's, the anchor's screen and where the scene stands, CSS pixels. */
export interface StageGeometry {
  w: number;
  h: number;
  /** The anchor item's box: what the halo is laid round. */
  anchor: Box;
  /** The anchor's screen: its centre and size (the one drawn exactly, else its first; none: its body's middle). */
  screen: Spot;
  /** Where the scene stands, from its top. */
  floor: number;
  /** Each item's floor with several items (its box's left and size, and where it stands); none with one, whose shadow
   *  is the scene's. */
  floors: { x: number; w: number; h: number; floor: number }[];
}

/** The display a person sees on the phone in `root`: the main one's, else the first other one's (a phone closed over its
 *  main display); null where none is drawn. */
export function seenScreen(root: Element | null | undefined): Element | null {
  return root?.querySelector("[data-lcd]") ?? root?.querySelector("[data-sub-display]") ?? null;
}

/** The stage's geometry of a scene. */
export function stageOf(scene: Scene): StageGeometry {
  const a = scene.items[scene.anchor];
  const whole = { x: 0, y: 0, w: scene.w, h: scene.h };
  const s = a?.screens.find((x) => x.exact !== null) ?? a?.screens[0];
  const body = a?.body ?? whole;
  return {
    w: scene.w,
    h: scene.h,
    anchor: a?.box ?? whole,
    screen: s
      ? { x: s.centre[0], y: s.centre[1], w: s.box.w, h: s.box.h }
      : { x: body.x + body.w / 2, y: body.y + body.h / 2, w: 0, h: 0 },
    floor: a?.floor ?? scene.h,
    floors:
      scene.items.length > 1 ? scene.items.map((i) => ({ x: i.box.x, w: i.box.w, h: i.box.h, floor: i.floor })) : [],
  };
}

/** The screen's light as the stage has it, 0..1 (0 with the phone off), from the status reports. */
export function screenLight(powered: boolean, display: number): number {
  return powered ? Math.min(100, Math.max(0, display)) / 100 : 0;
}

/** How far the halo reaches past the anchor's box, a share of its width (`globals.css`'s `--halo-reach`). */
export const HALO_REACH = 0.95;

/** The share of the lit dither's box that is whole (`globals.css`: the halo's box grown by ten sevenths). */
export const DITHER_WHOLE = 0.7;

function around(x: number, y: number, w: number, h: number): Spot {
  return { x: x - w / 2, y: y - h / 2, w, h };
}

function union(boxes: readonly Spot[]): Spot {
  const x0 = Math.min(...boxes.map((b) => b.x));
  const y0 = Math.min(...boxes.map((b) => b.y));
  const x1 = Math.max(...boxes.map((b) => b.x + b.w));
  const y1 = Math.max(...boxes.map((b) => b.y + b.h));
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

/** Where the stage's layers reach, CSS pixels in the scene (`globals.css`'s boxes): the dither under a lit halo (the
 *  halo's box grown by ten sevenths, centred on the scene), the halo, the floors, the unlit dither and the banding
 *  strip. */
export function stageExtent(g: StageGeometry): Spot {
  const reach = HALO_REACH * g.anchor.w;
  const floorH = Math.max(16, g.h * 0.07);
  return union([
    around(g.w / 2, g.h / 2, (g.w + 2 * reach) / DITHER_WHOLE, (g.h + 2 * reach) / DITHER_WHOLE),
    around(g.screen.x, g.anchor.y + g.anchor.h / 2, g.anchor.w + 2 * reach, g.anchor.h + 2 * reach),
    around(g.w / 2, g.floor, g.w * 1.5, 3 * floorH),
    ...g.floors.map((f) => around(f.x + f.w / 2, f.floor, f.w * 1.02, Math.max(16, f.h * 0.07))),
    around(g.anchor.x + g.anchor.w / 2, g.screen.y, g.anchor.w + 2 * reach, Math.max(48, g.anchor.h * 0.12)),
  ]);
}

/** How far past what the stage shows its box reaches on every side, a share of its larger side, for a phone `k` times
 *  the stage's size: a size's ease scales the phone's box from the step before (by up to two at the smallest steps, a
 *  fifth at a phone window's fit), the stage with it. */
export function windowMargin(k: number): number {
  return Math.min(0.5, Math.max(0.12, 0.12 + 0.5 * (1 - k)));
}

/** The stage's box over `visible` with a `margin` (a share of its larger side) on every side, within `extent`; null
 *  where nothing of the stage reaches the view. */
export function stageWindow(visible: Spot, margin: number, extent: Spot): Spot | null {
  const m = margin * Math.max(visible.w, visible.h);
  const x0 = Math.max(visible.x - m, extent.x);
  const y0 = Math.max(visible.y - m, extent.y);
  const x1 = Math.min(visible.x + visible.w + m, extent.x + extent.w);
  const y1 = Math.min(visible.y + visible.h + m, extent.y + extent.h);
  if (x1 <= x0 || y1 <= y0) return null;
  return { x: Math.floor(x0), y: Math.floor(y0), w: Math.ceil(x1) - Math.floor(x0), h: Math.ceil(y1) - Math.floor(y0) };
}

/** Whether box `a` holds box `b` whole (a null `a` holds nothing; a null `b` is held by anything). */
export function holds(a: Spot | null, b: Spot | null): boolean {
  if (b === null) return true;
  if (a === null) return false;
  return b.x >= a.x && b.y >= a.y && b.x + b.w <= a.x + a.w && b.y + b.h <= a.y + a.h;
}
