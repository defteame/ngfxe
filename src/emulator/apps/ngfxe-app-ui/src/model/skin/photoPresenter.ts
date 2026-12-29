// SPDX-License-Identifier: MPL-2.0
// The picture presenter (drawn by `features/phone/face/PhotoPhone.tsx`): a picture look's views as items of the scene,
// each picture in its card with its outlines as shapes (their chord rings, `./outline.ts`). The main display is
// pixel-exact in the anchor item (`./layout.ts`'s `photoGeometry`), which fixes the scene's scale; other views size by
// their own `scale` (else to the anchor's height or width), their screens filtered. In a pose with no main display the
// skin's first view that places it still fixes the scale, so the phone keeps one size. A communicator's scale is each
// pose's own display's (`scaleDisplay`).

import type { Face, Skin, SkinOutline, SkinView } from "../../core/types";
import { L, laidDisplay, photoGeometry, photoScale, scaleDisplay, type PhotoGeometry } from "./layout";
import { bySide, type PresentedView, type Presenter } from "./presenter";
import { PHONE, row, sceneHit, type Place, type SceneItem, type ScreenPlace, type Shape } from "./scene";

/** Whether a view is shown in a pose (a view that names none: in every pose). */
function inPose(v: Pick<SkinView, "poses">, pose: number): boolean {
  return v.poses.length === 0 || v.poses.includes(pose);
}

/** A view's place of a display (the main one), if it has one. */
export function screenOf(v: Pick<SkinView, "screens">, display = 0): SkinView["screens"][number] | undefined {
  return v.screens.find((s) => s.display === display);
}

/** A picture's part laid at `kx × ky` device pixels a picture pixel: its frame, resampled to whole device pixels. */
function framed(v: Pick<SkinView, "frame">, kx: number, ky: number): Pick<PhotoGeometry, "photoW" | "photoH" | "src"> {
  const [fx, fy, fw, fh] = v.frame;
  const photoW = Math.max(1, Math.round(fw * kx));
  const photoH = Math.max(1, Math.round(fh * ky));
  return { photoW, photoH, src: [fx, fy, fx + photoW / kx, fy + photoH / ky] };
}

/** An outline of a picture as a shape in the scene, through `at` (a picture's point in the scene): its chord ring, as
 *  the pointer takes it, placed point by point. */
function shapeOf(o: SkinOutline, at: (x: number, y: number) => [number, number]): Shape {
  return { polygon: o.chords.map(([x, y]) => at(x, y)) };
}

/** A view laid as an item from its box's corner: its picture `g` (device pixels) in its card, `exact` where its
 *  `display` is the scene's pixel-exact one (`g` then `photoGeometry`'s, whose screen is that display's place). */
function itemOf(
  v: SkinView,
  g: Pick<PhotoGeometry, "photoW" | "photoH" | "src">,
  exact: PhotoGeometry | null,
  display: number,
  dpr: number,
): SceneItem {
  const pad = L.cardPad;
  const w = g.photoW / dpr + 2 * pad;
  const h = g.photoH / dpr + 2 * pad;
  const bw = g.photoW / dpr;
  const bh = g.photoH / dpr;
  const [x0, y0, x1, y1] = g.src;
  const at = (px: number, py: number): [number, number] => [
    pad + ((px - x0) * bw) / (x1 - x0),
    pad + ((py - y0) * bh) / (y1 - y0),
  ];
  const own = screenOf(v, display);
  const screens: ScreenPlace[] = v.screens.map((s) => {
    if (exact && s === own) {
      return {
        display: s.display,
        box: { x: pad + exact.lcdX / dpr, y: pad + exact.lcdY / dpr, w: exact.lcdW / dpr, h: exact.lcdH / dpr },
        centre: [pad + (exact.lcdX + exact.lcdW / 2) / dpr, pad + (exact.lcdY + exact.lcdH / 2) / dpr],
        exact: { w: exact.lcdW, h: exact.lcdH, x: exact.lcdX, y: exact.lcdY },
        rotate: s.rotate,
      };
    }
    const [sx, sy, sw, sh] = s.rect;
    const [ax, ay] = at(sx, sy);
    const [bx, by] = at(sx + sw, sy + sh);
    return {
      display: s.display,
      box: { x: ax, y: ay, w: bx - ax, h: by - ay },
      centre: [(ax + bx) / 2, (ay + by) / 2],
      exact: null,
      rotate: s.rotate,
    };
  });
  const places: Place[] = [
    ...v.keys.map((k) => ({ key: k.key, shape: shapeOf(k.outline, at) })),
    ...v.moves.map((m) => ({ move: m.to, shape: shapeOf(m.outline, at) })),
  ];
  return {
    device: PHONE,
    view: v.id,
    side: v.side,
    box: { x: 0, y: 0, w, h },
    body: { x: pad, y: pad, w: bw, h: bh },
    // the phone stands where its frame ends, less the margin of ground a frame keeps round it
    floor: h - pad - bh * L.ground,
    screens,
    places,
    picture: { photoW: g.photoW, photoH: g.photoH, src: g.src },
  };
}

/** A view as the presenter offers it. */
function presented(v: SkinView): PresentedView {
  return {
    id: v.id,
    side: v.side,
    title: v.title,
    poses: v.poses,
    displays: v.screens.map((s) => s.display),
    keys: v.keys.map((k) => k.key),
    moves: v.moves.map((m) => m.to),
  };
}

/** The view of `skin` that is the phone's keyboard by itself, in this pose. */
export function keyboardView(skin: Pick<Skin, "views">, pose: number): SkinView | undefined {
  return skin.views.find((v) => v.side === "keyboard" && inPose(v, pose));
}

/** The photo presenter of `skin` on `face`, or null where it cannot show the phone as it stands: no
 *  front in the first pose, or no view that places a display its scale is of (`scaleDisplay`). */
export function photoPresenter(face: Face, skin: Skin): Presenter | null {
  // the keyboard by itself is no part of the whole phone: a close up has it (`./closeUp.ts`)
  const ordered = bySide(skin.views).filter((v) => v.side !== "keyboard");
  // each pose's display and the skin's first view that places it
  const poses = Array.from({ length: Math.max(1, face.poses.length) }, (_, pose) => {
    const display = scaleDisplay(face, pose);
    return { display, reference: ordered.find((v) => screenOf(v, display)) };
  });
  const front = ordered.find((v) => inPose(v, 0) && v.side === "front");
  if (front === undefined || poses.some((p) => p.reference === undefined)) return null;
  // the views shown in a pose, the anchor among them, and the view whose display fixes the scale — the anchor's where it
  // places it, else the skin's first — with that display's rectangle
  const fixed = (pose: number, views: readonly string[]) => {
    const shown = ordered.filter((v) => inPose(v, pose) && views.includes(v.id));
    const { display, reference = front } = poses[pose] ?? poses[0] ?? { display: 0 };
    const anchorView = shown.find((v) => screenOf(v, display)) ?? shown[0];
    const fixing = anchorView && screenOf(anchorView, display) ? anchorView : reference;
    const place = screenOf(fixing, display);
    const screen = place?.rect ?? [0, 0, 1, 1];
    return { shown, anchorView, fixing, display, laid: laidDisplay(face, display), screen, rotate: place?.rotate ?? 0 };
  };
  const self: Presenter = {
    kind: "picture",
    skin,
    face,
    views: (pose) => ordered.filter((v) => inPose(v, pose)).map(presented),
    shown: (pose) => {
      const front = ordered.find((v) => inPose(v, pose) && v.side === "front");
      return front ? [front.id] : [];
    },
    layout({ pose, views, scale, dpr }) {
      const { shown, anchorView, fixing, display, laid, screen, rotate } = fixed(pose, views);
      const g = photoGeometry(laid, { view: fixing, screen, rotate }, scale);
      const kx = g.photoW / (g.src[2] - g.src[0]);
      const ky = g.photoH / (g.src[3] - g.src[1]);
      const k = (v: SkinView): [number, number] => {
        if (v === fixing) return [kx, ky];
        if (v.scale && fixing.scale) {
          // picture pixels a millimetre, the fixing view's to this one's
          const mm = fixing.scale / v.scale;
          return [kx * mm, ky * mm];
        }
        // no scale: to the fixing view's height — a top or a bottom view to its width
        const across = v.side === "top" || v.side === "bottom";
        const s = across ? g.photoW / Math.max(1, v.frame[2]) : g.photoH / Math.max(1, v.frame[3]);
        return [s, s];
      };
      const items = shown.map((v) =>
        v === fixing ? itemOf(v, g, g, display, dpr) : itemOf(v, framed(v, ...k(v)), null, display, dpr),
      );
      return { pose, scale, dpr, ...row(items, anchorView ? shown.indexOf(anchorView) : 0) };
    },
    perMm({ pose, views }) {
      const { fixing, laid, screen, rotate } = fixed(pose, views);
      if (fixing.scale === null || !(fixing.scale > 0)) return null;
      // device pixels a picture pixel at scale 1 (`photoGeometry`'s, both ways), times the picture's pixels a
      // millimetre
      return photoScale(laid, { screen, rotate }) * fixing.scale;
    },
    hit: (scene, x, y) => sceneHit(scene, x, y),
  };
  return self;
}
