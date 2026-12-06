// SPDX-License-Identifier: MPL-2.0
// The Generic presenter (drawn by `features/phone/face/DrawnPhone.tsx`): the phone drawn from its face, built in. It
// draws each pose's front with its main display (else its first) and the keys the pose reaches by `./layout.ts`'s
// rules, in a Generic skin's colours or the phone's own. Each key is one shape (`./drawn.ts`) both drawn and hit, so
// the presenter's answer is what the browser hit-tests (`test/e2e.mjs` holds them equal). Built round the main display,
// the phone keeps its size whichever display a pose shows.

import type { Face, Skin } from "../../core/types";
import { drawnLayout, type DrawnLayout } from "./drawn";
import { drawnKeys } from "./layout";
import { reachedKeys, type PresentedView, type Presenter } from "./presenter";
import { PHONE, row, sceneHit, type SceneItem } from "./scene";

/** The display Generic draws in a pose: the main one where the pose shows it, else the pose's first; null for a pose
 *  that shows none. */
export function genericDisplay(face: Pick<Face, "poses" | "displays">, pose: number): number | null {
  const p = face.poses[pose];
  const shown = p ? p.displays : face.displays.length > 0 ? face.displays.map((_, i) => i) : [0];
  return shown.includes(0) ? 0 : (shown[0] ?? null);
}

/** A display's size in phone pixels (the main one's: the face's screen). */
function displaySize(face: Pick<Face, "lcd_w" | "lcd_h" | "displays">, display: number | null): [number, number] {
  if (display === null || display === 0) return [face.lcd_w, face.lcd_h];
  const d = face.displays[display];
  return d ? [d.w, d.h] : [face.lcd_w, face.lcd_h];
}

/** The id of Generic's front in a pose: `front`, or `<pose>-front` on a phone of several poses. */
function genericView(face: Pick<Face, "poses">, pose: number): string {
  const p = face.poses[pose];
  return face.poses.length > 0 && p ? `${p.id}-front` : "front";
}

/** The drawn phone laid out in a pose at a scale (device pixels a phone pixel) and a device pixel ratio: built round the
 *  main display's CSS width, the display the pose shows behind the glass; its corners the theme's (`corner`: 1 the
 *  default's). */
export function genericLayout(face: Face, pose: number, scale: number, dpr: number, corner = 1): DrawnLayout {
  const display = genericDisplay(face, pose);
  const [pw, ph] = displaySize(face, display);
  const k = drawnKeys(face.names, face.kinds, reachedKeys(face, pose));
  return drawnLayout(
    k,
    (face.lcd_w * scale) / dpr,
    display === null ? null : { w: (pw * scale) / dpr, h: (ph * scale) / dpr },
    corner,
  );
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
      poses: face.poses.length > 0 ? [pose] : [],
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
        const [pw, ph] = displaySize(face, display);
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
                    exact: display === 0 ? { w: pw * scale, h: ph * scale } : null,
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
