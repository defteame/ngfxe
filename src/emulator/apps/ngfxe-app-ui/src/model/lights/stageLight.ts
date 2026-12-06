// SPDX-License-Identifier: MPL-2.0
// The Screen light stage's sliders: strength (0 none, the stage Minimal's; 1 the theme's; up to 2) and saturation (0 a
// grey-white light of the same lightness; 1 the picture's colour; up to 2, three quarters of a colour's white taken
// out). They belong to the light, whatever throws it (the screen, `./ambient.ts`, or the phone's own lights).
//
// Kept per browser (`ngfxe.stage.strength`, `ngfxe.stage.saturation`, percent) and put on the stage element as CSS
// custom properties (`--stage-light-strength`, `--stage-light-saturation`) that the halo is made from (`globals.css`).
// A slider's move is one style write and one halo paint: nothing is sampled again, laid out or rendered by React. At
// the defaults nothing is written, so the stage is unchanged to the pixel.

import { roundHundredths } from "../../shared/lib/round";

/** The light's two values, each a share of the default. */
export interface StageLight {
  strength: number;
  saturation: number;
}

/** The defaults. */
export const LIGHT_DEFAULT: StageLight = { strength: 1, saturation: 1 };
export const LIGHT_MAX = 2;
export const LIGHT_STEP = 0.05;

/** The keys the two are kept under, per browser (percent). */
export const STRENGTH_KEY = "ngfxe.stage.strength";
export const SATURATION_KEY = "ngfxe.stage.saturation";

/** A value within the sliders' range and on their steps; anything not a number, the default. */
export function lightValue(v: number): number {
  if (!Number.isFinite(v)) return 1;
  const stepped = Math.round(Math.min(LIGHT_MAX, Math.max(0, v)) / LIGHT_STEP) * LIGHT_STEP;
  return roundHundredths(stepped);
}

function kept(v: string | null): number {
  return v === null || v.trim() === "" ? NaN : Number(v) / 100;
}

/** The light a browser kept (the two keys' values), else the default. */
export function lightOf(strength: string | null, saturation: string | null): StageLight {
  return { strength: lightValue(kept(strength)), saturation: lightValue(kept(saturation)) };
}

export function isDefaultLight(l: StageLight): boolean {
  return l.strength === LIGHT_DEFAULT.strength && l.saturation === LIGHT_DEFAULT.saturation;
}

/** A share as people read it: `120 %`. */
export function percent(v: number): string {
  return `${Math.round(v * 100)} %`;
}

/** Whether this browser can recolour the light (CSS relative colours: Chrome and Edge 119, Safari 16.4, Firefox 128);
 *  elsewhere the saturation stays the picture's and its slider says so. */
export function canSaturate(): boolean {
  try {
    return typeof CSS !== "undefined" && CSS.supports("color", "oklch(from red l calc(c * 2) h)");
  } catch {
    return false;
  }
}

/** Puts a light on a stage element (`[data-stage-lights]`): its two properties where not the default, `data-light-off`
 *  where its strength is 0 (the sheet shows Minimal's stage), and `data-light-recoloured` (`less` or `more`) where its
 *  saturation is not the picture's (the sheet recolours the zones: less chroma at the same lightness, or less white).
 */
export function applyLight(el: HTMLElement, l: StageLight): void {
  const set = (property: string, value: number) => {
    if (value === 1) el.style.removeProperty(property);
    else if (el.style.getPropertyValue(property) !== String(value)) el.style.setProperty(property, String(value));
  };
  set("--stage-light-strength", l.strength);
  set("--stage-light-saturation", l.saturation);
  el.toggleAttribute("data-light-off", l.strength === 0);
  if (l.saturation === 1) el.removeAttribute("data-light-recoloured");
  else el.setAttribute("data-light-recoloured", l.saturation < 1 ? "less" : "more");
}

/** A light shown on every stage of the page while a slider moves, before it is kept (`setStageLight` keeps it;
 *  `Stage.tsx` puts the kept one on a new stage). */
export function previewLight(l: StageLight, root: ParentNode = document): void {
  for (const el of root.querySelectorAll<HTMLElement>("[data-stage-lights]")) applyLight(el, l);
}
