// SPDX-License-Identifier: MPL-2.0
// Every look of every registered board (`@ngfxe/core/skin-cases`: each picture look, and Generic) at "as large as fits"
// on a desktop's, a tablet's and a phone's windows, for what stands over the stage beside or above the phone: the
// toasts' lane and the asks.

import { SKIN_FACES } from "@ngfxe/core/skin-cases";
import { TOAST_LANE, type ToastBox, type ToastRoom } from "@ngfxe/ui-kit/components/sonner";

import type { Face } from "../core/types";
import { genericPresenter } from "../model/skin/genericPresenter";
import { photoPresenter } from "../model/skin/photoPresenter";
import type { Presenter } from "../model/skin/presenter";
import { fitScale, floatingSets, keysClear, type Box } from "../model/skin/scene";
import { stageKeep } from "../shared/layout/occluders";
import { MENU, menuMode } from "../shared/layout/shell";

/** The chrome's sizes the windows are laid out with (the default theme's): the menu's panel and rail, the top bar and
 *  the status bar. */
const PANEL = 400;
const RAIL = 48;
const BARS_TOP = 48;
const BARS_BOTTOM = 32;
/** A phone's bar under the stage, and its meters' band beside its controls (what the controls leave of the row). */
export const PHONE_BAR = 44;
const PHONE_CONTROLS = 180;

function presentersOf(face: Face): Presenter[] {
  const out: Presenter[] = [];
  for (const s of face.skins) {
    const p = s.kind === "picture" ? photoPresenter(face, s) : null;
    if (p) out.push(p);
  }
  out.push(genericPresenter(face, face.skins.find((s) => s.kind === "generic") ?? null));
  return out;
}

export interface Win {
  tag: string;
  width: number;
  height: number;
  /** under a finger (or a phone-shaped window): the kit's top presentation */
  finger: boolean;
  /** the menu beside the stage: docked open (its width), its rail, or none (a sheet) */
  menu: number;
  immersive: boolean;
  dpr: number;
}

export const WINDOWS: Win[] = [
  ...[1024, 1280, 1440, 1920, 2560].flatMap((width) =>
    [600, 768, 900, 1080, 1440].flatMap((height) =>
      [PANEL, RAIL].map((menu) => ({
        tag: `desktop ${width}x${height} ${menu === PANEL ? "docked" : "rail"}`,
        width,
        height,
        finger: false,
        menu,
        immersive: false,
        dpr: 1,
      })),
    ),
  ),
  ...[
    [768, 1024],
    [820, 1180],
    [1024, 1366],
  ].map(([width = 0, height = 0]) => ({
    tag: `tablet ${width}x${height}`,
    width,
    height,
    finger: true,
    menu: width >= MENU.dockFrom ? PANEL : RAIL,
    immersive: false,
    dpr: 2,
  })),
  ...[
    [375, 667],
    [390, 844],
    [412, 915],
    [430, 932],
  ].flatMap(([width = 0, height = 0]) => [
    { tag: `phone ${width}x${height}`, width, height, finger: true, menu: 0, immersive: false, dpr: 3 },
    { tag: `phone ${width}x${height} immersive`, width, height, finger: true, menu: 0, immersive: true, dpr: 3 },
    {
      tag: `phone ${height}x${width} turned`,
      width: height,
      height: width,
      finger: true,
      menu: 0,
      immersive: false,
      dpr: 3,
    },
  ]),
];

/** Whether a window is a phone's (its shell the phone's: narrow, or short under a finger). */
export const phoneWindow = (w: Win) => w.tag.startsWith("phone");

/** The room the phone view gives the kit on a window, the scene shown at Fit; and the stage's room and the scene. */
export function roomOn(p: Presenter, w: Win) {
  const phone = phoneWindow(w);
  const turned = phone && w.width > w.height;
  // a larger window: the top bar over the stage, the status bar under it; a phone's: its bar under the stage (none
  // turned on its side); the immersive view: the stage the whole window
  const top = w.immersive || phone ? 0 : BARS_TOP;
  const bottom = w.immersive || turned ? 0 : phone ? PHONE_BAR : BARS_BOTTOM;
  const stage: ToastBox = { left: w.menu, top, width: w.width - w.menu, height: w.height - top - bottom };
  const room = { width: stage.width, height: stage.height, dpr: w.dpr };
  const sceneAt = (scale: number) => p.layout({ pose: 0, views: p.shown(0), scale, dpr: w.dpr });
  // what floats, as a shell would measure it: a turned phone's status over its controls, the immersive handle
  const corners = floatingSets(room, {
    phone,
    turned,
    immersive: w.immersive,
    inset: 16,
    sizes: {
      aside: turned ? { w: 206, h: 128 } : null,
      handle: w.finger ? { w: 80, h: 44 } : { w: 64, h: 24 },
      lane: { one: TOAST_LANE.band, two: TOAST_LANE.two },
    },
  });
  // what the drawn phone keeps from the bars and the menu, as the stage has it
  const keep = stageKeep(phone ? "phone" : w.finger ? "tablet" : "desktop", menuMode(w.width, w.height), w.immersive);
  const fit = fitScale(p.kind === "generic" ? { ...room, keep } : room, sceneAt, corners);
  const scene = sceneAt(fit);
  const inStage = (b: ToastBox): Box => ({ x: b.left - stage.left, y: b.top - stage.top, w: b.width, h: b.height });
  // the bars' band: a larger window's top bar; a phone's meters beside its controls (where its bar stands when back,
  // over the stage, in the immersive view); none for a phone turned on its side
  const bar: ToastBox | null = !phone
    ? { left: 0, top: 0, width: w.width, height: BARS_TOP }
    : turned
      ? null
      : { left: 10, top: w.height - PHONE_BAR, width: w.width - PHONE_CONTROLS, height: PHONE_BAR };
  const toasts: ToastRoom = { stage, clear: (b) => keysClear(scene, room, inStage(b)), bar };
  return { toasts, scene, room, inStage, fit, phone, turned };
}

export const SUITE = SKIN_FACES.flatMap(({ name, face }) =>
  presentersOf(face).map((p) => ({ title: `${name}: ${p.skin ? p.skin.id : "generic"}`, p, face })),
);
