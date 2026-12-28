// SPDX-License-Identifier: MPL-2.0
// The page's own estimates of what its stage holds, apart from any figure the browser gives (the beat's `est`): an
// iPhone's WebKit counts a page's decoded pictures, canvases and composited layers against its process, and reports no
// figure for them. Each is computed from what the page lays out, at the device's pixels:
//
// - **decoded**: each picture shown on the stage at its own size (`naturalWidth` × `naturalHeight`, four octets a
//   pixel), as a browser holds it once decoded;
// - **canvas**: each canvas's backing (`width` × `height`, four octets a pixel): the screen's, and a photo's lights (a
//   glow and a bloom over the box its blur reaches, painted with the picture: counted here once, never again as a
//   layer);
// - **layers**: the page's root, one layer the window's size (its layout viewport, the root element's client box; a
//   browser always composites it); each element the stage's own rules make a layer (a `will-change` of opacity or
//   transform: the stage's light while lit, a drawn phone's edge lights, at any opacity, since the
//   browser keeps the layer even at 0; or a running transform, a size's ease), and the floor beneath the stage's light,
//   a layer by overlap while that light is one. Each at its box within what clips it (the stage's layers within the
//   stage's box; the phone's within the scroller's view) × the device's pixel ratio squared, four octets a pixel. One
//   not laid out (no box, `display: none`, hidden) is not counted. The photo's shadow, glow, vibra look, lights and
//   keypad light paint with the picture, with no layer of their own (the drawn phone's vibra look with its art); the
//   stage's dither is none either, and is hidden while the phone's box eases (where overlap would make it one).
//
// Estimates, labelled so on the wire and in the review: the stage's own floor. The browser may make more layers by
// overlap at large sizes (the phone's box, its frame, its scroller and the photo's box over the stage's light: at the
// 3220's largest size 35 of the 46 device megapixels its compositor held, measured), which no rule of the page names
// and no estimate holds; it may also tile a layer, drop one off screen or share one.

import { boxOf } from "@ngfxe/ui-kit/frame";

/** The estimates, MB (2^20 octets), and the layers counted. */
export interface Estimate {
  decoded_mb: number;
  canvas_mb: number;
  layer_mb: number;
  layers: number;
}

const MB = 1024 * 1024;

/** Where the stage's own layers are (`.stage`, behind the phone), and the phone's scene. */
const STAGE = ".stage";
const SCENE = "[data-phone-keys], [data-scene-host]";

/** A box: left, top, right, bottom (CSS pixels). */
type Box = [number, number, number, number];

const edgesOf = (el: Element): Box => {
  const r = boxOf(el);
  return [r.left, r.top, r.left + r.width, r.top + r.height];
};

/** The area of `b` within `clip` (all of it where there is no clip), CSS pixels squared. */
function areaWithin(b: Box, clip: Box | null): number {
  const [l, t, r, bt] = clip
    ? [Math.max(b[0], clip[0]), Math.max(b[1], clip[1]), Math.min(b[2], clip[2]), Math.min(b[3], clip[3])]
    : b;
  return Math.max(0, r - l) * Math.max(0, bt - t);
}

/** Whether `el` is laid out and not hidden (opacity aside: a layer is kept whatever its opacity). */
function shown(el: Element, cs: CSSStyleDeclaration): boolean {
  if (cs.display === "none" || cs.visibility === "hidden") return false;
  const r = boxOf(el);
  return r.width > 0 && r.height > 0;
}

/** Whether the page's own rules make `el` a layer: a `will-change` of opacity or transform, or a transform running. */
function layered(el: Element, cs: CSSStyleDeclaration): boolean {
  const will = cs.getPropertyValue("will-change");
  if (/\b(opacity|transform)\b/.test(will)) return true;
  // a browser without the Web Animations API (an older one, a test's DOM) has none running
  const get = (el as { getAnimations?: unknown }).getAnimations;
  const running = typeof get === "function" ? (get as () => Animation[]).call(el) : [];
  return running.some((a) => {
    if (a.playState !== "running") return false;
    try {
      return (
        (a.effect as KeyframeEffect | null)?.getKeyframes().some((k) => "transform" in k || "translate" in k) ?? false
      );
    } catch {
      return false;
    }
  });
}

/** The elements under `host` that may be layers: every element except those inside an SVG (the SVG itself is one). */
function candidates(host: Element): Element[] {
  return [...host.querySelectorAll("*")].filter((el) => !el.parentElement?.closest("svg"));
}

/** The stage's estimates in `root` (the page's document) at `dpr`. */
export function estimate(root: ParentNode, dpr: number): Estimate {
  let decoded = 0;
  for (const img of root.querySelectorAll<HTMLImageElement>("[data-phone-keys] img, [data-scene-host] img")) {
    if (img.complete && img.naturalWidth > 0) decoded += img.naturalWidth * img.naturalHeight * 4;
  }
  let canvas = 0;
  for (const c of root.querySelectorAll<HTMLCanvasElement>("canvas")) {
    canvas += (c.width || 0) * (c.height || 0) * 4;
  }
  const px = dpr * dpr * 4;
  let layer = 0;
  let layers = 0;
  const count = (el: Element, clip: Box | null) => {
    const a = areaWithin(edgesOf(el), clip);
    if (a <= 0) return;
    layer += a * px;
    layers++;
  };
  const styleOf = (el: Element) => (el.ownerDocument.defaultView ?? globalThis).getComputedStyle(el);
  // the page's root: the window's size, as its layout viewport (the root element's client box; the stage's page has no
  // scrollbar, so the two agree)
  const page = (root as Partial<Document>).documentElement;
  if (page) {
    layer += page.clientWidth * page.clientHeight * px;
    layers++;
  }
  // the stage's layers, clipped to its box
  for (const stage of root.querySelectorAll(STAGE)) {
    const clip = edgesOf(stage);
    let lit = false;
    for (const el of candidates(stage)) {
      // a canvas is counted by its backing, above
      if (el instanceof HTMLCanvasElement) continue;
      const cs = styleOf(el);
      if (!shown(el, cs) || !layered(el, cs)) continue;
      count(el, clip);
      if (el.classList.contains("stage-ambient")) lit = true;
    }
    // the floor, beneath the light: a layer by overlap while that is one
    if (lit) {
      for (const floor of stage.querySelectorAll(".stage-floor")) {
        const cs = styleOf(floor);
        if (shown(floor, cs) && !layered(floor, cs)) count(floor, clip);
      }
    }
  }
  // the phone's, within the scroller's view
  const scroller = root.querySelector("[data-phone-scroll]");
  const view = scroller ? edgesOf(scroller) : null;
  const seen = new Set<Element>();
  for (const host of root.querySelectorAll(SCENE)) {
    for (const el of [host, ...candidates(host)]) {
      if (seen.has(el) || el instanceof HTMLCanvasElement) continue;
      seen.add(el);
      const cs = styleOf(el);
      if (shown(el, cs) && layered(el, cs)) count(el, view);
    }
  }
  return { decoded_mb: decoded / MB, canvas_mb: canvas / MB, layer_mb: layer / MB, layers };
}

/** How many of the phone's lights are lit now: each light once (a photo's light is a glow and a bloom), lit where any
 *  of its elements' opacity (the level its code writes) is above 0. */
export function lightsLit(root: ParentNode): number {
  const lit = new Set<string>();
  for (const el of root.querySelectorAll<HTMLElement | SVGElement>("[data-light]")) {
    const o = Number(el.style.opacity || "0");
    if (o > 0) lit.add(el.getAttribute("data-light") ?? "");
  }
  return lit.size;
}
