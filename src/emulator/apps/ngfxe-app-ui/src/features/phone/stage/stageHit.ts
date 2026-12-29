// SPDX-License-Identifier: MPL-2.0
// The stage's one hit test: what a page point (client pixels) finds on the phone, a key or a move its presenter places
// there, or nothing (the stage's ground). Everything asking whether a point is a key's reads it here (the immersive
// view's tap on the ground, the test drivers' `window.__ngfxe.hit`), so what a key takes is never anyone else's; where
// a touch area grows past its outline, this is what grows.

import { laidBoxOf } from "@ngfxe/ui-kit/frame";

import type { Presenter } from "../../../model/skin/presenter";
import type { Hit, Scene } from "../../../model/skin/scene";

/** What is at a page point on the phone's stage (`stage`: the phone's box, the scene's corner): a key, a move, or null
 *  (the ground). */
export function stageHitAt(
  presenter: Presenter,
  scene: Scene,
  stage: Pick<HTMLElement, "getBoundingClientRect">,
  x: number,
  y: number,
): Hit | null {
  const at = laidBoxOf(stage);
  return presenter.hit(scene, x - at.left, y - at.top);
}
