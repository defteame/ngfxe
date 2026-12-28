// SPDX-License-Identifier: MPL-2.0
// The Generic presenter (drawn by `features/phone/face/DrawnPhone.tsx`): the phone drawn from its face, built in. It
// draws each pose's front with its main display (else its first) and the keys the pose reaches, each in its place
// (`./keys.ts`'s `keyPlaces`), in a Generic skin's colours or the phone's own. Each key is one shape (`./drawn.ts`)
// both drawn and hit, so the presenter's answer is what the browser hit-tests (`test/e2e.mjs` holds them equal). Built
// round the main display, the phone keeps its size whichever display a pose shows; a communicator, a phone closed and
// another machine open, is built round the display of each pose, and where its keys are beside a wide display or on a
// keyboard it is drawn so (`./drawnWide.ts`).

import { pictureSize } from "@ngfxe/core";

import type { Face, Skin } from "../../core/types";
import { drawnLayout, type DrawnLayout, type PlacedKey } from "./drawn";
import { isWide, wideLayout } from "./drawnWide";
import { keyPlaces, placeOrder } from "./keys";
import { glassOf, glassRound, type Sides } from "./layout";
import { reachedKeys, type PresentedView, type Presenter } from "./presenter";
import { PHONE, row, sceneHit, type SceneItem } from "./scene";

/** The display Generic draws in a pose: the main one where the pose shows it, else the pose's first; null for a pose
 *  that shows none. */
export function genericDisplay(face: Pick<Face, "poses" | "displays">, pose: number): number | null {
  const p = face.poses[pose];
  const shown = p ? p.displays : face.displays.length > 0 ? face.displays.map((_, i) => i) : [0];
  return shown.includes(0) ? 0 : (shown[0] ?? null);
}

/** A display's size at `scale`, device pixels (the main one's: the face's screen), its cells in their glass's shape
 *  where it is a monochrome one. */
function displaySize(
  face: Pick<Face, "lcd_w" | "lcd_h" | "displays">,
  display: number | null,
  scale: number,
): [number, number] {
  const d = face.displays[display ?? 0];
  const glass = d?.glass ?? null;
  return display === null || display === 0 || d === undefined
    ? pictureSize(face.lcd_w, face.lcd_h, scale, glass)
    : pictureSize(d.w, d.h, scale, glass);
}

/** How far a monochrome main display's glass shows round its cells on the drawn phone, device pixels: as far as in the
 *  phone's own window (`glassRound`), its left and right sides alike, since nothing else here says why the picture
 *  would stand off the phone's middle. */
export function drawnRound(face: Pick<Face, "lcd_w" | "lcd_h" | "displays">, scale: number): Sides {
  const [left, top, right, bottom] = glassRound(face, scale);
  const side = Math.round((left + right) / 2);
  return [side, top, side, bottom];
}

/** The id of Generic's front in a pose: `front`, or `<pose>-front` on a phone of several poses. */
function genericView(face: Pick<Face, "poses">, pose: number): string {
  const p = face.poses[pose];
  return face.poses.length > 1 && p ? `${p.id}-front` : "front";
}

/** The keys a pose reaches that are on the phone, each with its place, in the order a screen reader goes through them. */
function placedIn(face: Face, pose: number): PlacedKey[] {
  const reached = reachedKeys(face, pose);
  return keyPlaces(face)
    .flatMap((place, key) => (place !== null && reached.has(key) ? [{ key, place }] : []))
    .sort((a, b) => placeOrder(a.place) - placeOrder(b.place));
}

/** The drawn phone laid out in a pose at a scale (device pixels a phone pixel) and a device pixel ratio: built round the
 *  main display's CSS width (a communicator's: the pose's own display's), the display the pose shows behind the glass;
 *  its corners the theme's (`corner`: 1 the default's). */
export function genericLayout(face: Face, pose: number, scale: number, dpr: number, corner = 1): DrawnLayout {
  const display = genericDisplay(face, pose);
  const [pw, ph] = displaySize(face, display, scale);
  const [left, top, right, bottom] = drawnRound(face, scale);
  const round: Sides = [left / dpr, top / dpr, right / dpr, bottom / dpr];
  const glass = display === 0 && glassOf(face) !== null ? { round } : {};
  const shown = display === null ? null : { w: pw / dpr, h: ph / dpr, ...glass };
  const placed = placedIn(face, pose);
  const across = face.form === "communicator" && shown !== null ? shown.w : (face.lcd_w * scale) / dpr;
  return isWide(placed) ? wideLayout(placed, across, shown, corner) : drawnLayout(placed, across, shown, corner);
}

/** The Generic presenter on `face`, in `skin`'s colours (a Generic skin of the face; null: the page's
 *  own). */
export function genericPresenter(face: Face, skin: Skin | null): Presenter {
  const view = (pose: number): PresentedView => {
    const display = genericDisplay(face, pose);
    return {
      id: genericView(face, pose),
      side: "front",
      title: "Front",
      poses: face.poses.length > 1 ? [pose] : [],
      displays: display === null ? [] : [display],
      keys: genericLayout(face, pose, 1, 1).keys.map((x) => x.key),
      moves: [],
    };
  };
  return {
    kind: "generic",
    skin,
    face,
    views: (pose) => [view(pose)],
    shown: (pose) => [genericView(face, pose)],
    layout({ pose, views, scale, dpr, corner = 1 }) {
      const id = genericView(face, pose);
      const items: SceneItem[] = [];
      if (views.includes(id)) {
        const display = genericDisplay(face, pose);
        const d = genericLayout(face, pose, scale, dpr, corner);
        const [pw, ph] = displaySize(face, display, scale);
        items.push({
          device: PHONE,
          view: id,
          side: "front",
          box: d.box,
          body: d.body,
          floor: d.box.y + d.box.h,
          screens:
            display === null
              ? []
              : [
                  {
                    display,
                    box: d.screen,
                    centre: [d.screen.x + d.screen.w / 2, d.screen.y + d.screen.h / 2],
                    exact: display === 0 ? { w: pw, h: ph } : null,
                    rotate: 0,
                  },
                ],
          places: d.keys.map((x) => ({ key: x.key, shape: x.shape })),
          picture: null,
        });
      }
      return { pose, scale, dpr, corner, ...row(items, 0) };
    },
    // drawn from the face, which gives no millimetres: no real size
    perMm: () => null,
    hit: (scene, x, y) => sceneHit(scene, x, y),
  };
}
