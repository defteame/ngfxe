// SPDX-License-Identifier: MPL-2.0
// The vibra look on a face: while the motor runs (`../../../model/feel/motor.ts`) and the person wants it
// (`vibraLook`), the face's root is marked `data-vibra`, and its two boxes (`.vibraEcho` beneath the phone, `.vibraRim`
// over its casing) show at their strength (`--vibra-alpha`, a painted transition, never the compositor's), stepping at
// the beat. The phone never moves and is never filtered. The boxes exist only while the motor or its fade runs
// (`data-vibra-shown`): at rest nothing is laid out, painted or composited for them. They come back as the motor starts
// (styled at rest's strength first, so the rise runs from it) and go once the fall has run. Written to the page at each
// motor change, never a render.
//
// Each time it is shown, the look is laid out afresh where the face's layout changed (`layOut`): the outline
// (`./vibraEdge.ts`: a picture's own alpha, read once per picture; the drawn body's rounded box), the clipping box, the
// screen's and keys' boxes; then the echo's strips along each side (or the rim's bands where there is too little room
// outside), each a small box, never one of the phone's size. Nothing is drawn beside the phone.

import { useEffect, type RefObject } from "react";

import { laidBoxOf, laidNow } from "@ngfxe/ui-kit/frame";

import { useApp } from "../../../store/context";
import styles from "./Face.module.css";
import {
  alphaRows,
  boxOutline,
  ECHO_REACH,
  echoPlaces,
  edgeStrips,
  inkOf,
  luminanceAt,
  photoOutline,
  rimDepth,
  roomOutside,
  sidePieces,
  SIDES,
  stripBox,
  type Box,
  type Outline,
  type Rounded,
  type Rows,
  type Side,
} from "./vibraEdge";
import { loadImage } from "../../../shared/lib/image";

/** How long past the fall's own time the boxes go, ms: the fall's last frame drawn first. */
const FALL_SLACK_MS = 20;

/** A picture's echo: strips per side (each a band of rows, as wide as its edge's range there plus the echo's reach). */
const PHOTO_STRIPS = 6;

/** How far a strip reaches in from the edge: the rim's widest band and a margin, CSS pixels. */
const STRIP_IN = 9;

/** The face's anchor (`data-vibra-look`: the outline's box, and a picture's picture), a child of its root. */
function anchorOf(root: HTMLElement): HTMLElement | null {
  return root.querySelector<HTMLElement>(":scope > [data-vibra-look]");
}

/** The face's look boxes: beneath the phone, over its casing. */
function boxesOf(root: HTMLElement): { echo: HTMLElement | null; rim: HTMLElement | null } {
  return {
    echo: root.querySelector<HTMLElement>(":scope > [data-vibra-echo]"),
    // the rim box is the face's own (the drawn phone) or its picture box's (a picture look: it paints with the picture)
    rim: root.querySelector<HTMLElement>(":scope > [data-vibra-rim], :scope > div > [data-vibra-rim]"),
  };
}

/** The look's fall from its box's style now, ms (`--vibra-fall` once the mark is off); 0 where none is read. */
function fallMs(root: HTMLElement): number {
  const box = boxesOf(root).echo;
  if (!box) return 0;
  const first = getComputedStyle(box).transitionDuration.split(",")[0]?.trim() ?? "";
  const n = Number.parseFloat(first);
  if (Number.isNaN(n)) return 0;
  return first.endsWith("ms") ? n : n * 1000;
}

/** Each picture's rows, read once (a promise, so a picture is read once however often asked); null where unreadable. */
const rowsByPicture = new Map<string, Promise<Rows | null>>();

/** A picture's rows: drawn on a canvas, its pixels read. */
function rowsOf(url: string): Promise<Rows | null> {
  let p = rowsByPicture.get(url);
  if (!p) {
    p = loadImage(url).then((img) => {
      if (img === null) return null;
      try {
        const c = document.createElement("canvas");
        c.width = img.naturalWidth;
        c.height = img.naturalHeight;
        const g = c.getContext("2d", { willReadFrequently: true });
        if (!g) return null;
        g.drawImage(img, 0, 0);
        return alphaRows(g.getImageData(0, 0, c.width, c.height).data, c.width, c.height);
      } catch {
        return null;
      }
    });
    rowsByPicture.set(url, p);
  }
  return p;
}

/** The box that clips `el`: every clipping ancestor's, and the page's own (its root's box as the window shows it). */
function clipOf(el: HTMLElement): Box {
  const page = laidNow();
  const r = { left: 0, top: 0, right: page.width, bottom: page.height };
  for (let e = el.parentElement; e && e !== document.documentElement; e = e.parentElement) {
    const cs = getComputedStyle(e);
    if (cs.overflowX === "visible" && cs.overflowY === "visible") continue;
    const b = laidBoxOf(e);
    r.left = Math.max(r.left, b.left);
    r.top = Math.max(r.top, b.top);
    r.right = Math.min(r.right, b.right);
    r.bottom = Math.min(r.bottom, b.bottom);
  }
  return r;
}

/** Two lengths of a style value (`"12px 30px"`), CSS pixels; 0 for a missing one. */
function pair(v: string): [number, number] {
  const [a, b] = v.split(" ").map((x) => Number.parseFloat(x));
  return [Number.isFinite(a) ? (a ?? 0) : 0, Number.isFinite(b) ? (b ?? 0) : 0];
}

/** A box's corners from its `border-radius` (one to four lengths, in shorthand order): top-left, top-right,
 *  bottom-right, bottom-left, CSS pixels. */
function corners(v: string): [number, number, number, number] {
  const r = v
    .split("/")[0]
    ?.trim()
    .split(/\s+/)
    .map((x) => Number.parseFloat(x) || 0) ?? [0];
  const a = r[0] ?? 0;
  const b = r[1] ?? a;
  const c = r[2] ?? a;
  return [a, b, c, r[3] ?? b];
}

/** A colour's relative luminance from its computed `rgb()`; null for none. */
function luminanceOf(css: string): number | null {
  const m = /rgba?\(([\d.]+)[, ]+([\d.]+)[, ]+([\d.]+)/.exec(css);
  if (!m) return null;
  return luminanceAt([Number(m[1]), Number(m[2]), Number(m[3]), 255], 0);
}

/** The keys on a drawn body's `side` as its anchor lists them (`data-side-keys`), the face's own pixels. */
function sideKeysOf(anchor: HTMLElement, side: Side): Rounded[] {
  try {
    const all = JSON.parse(anchor.dataset.sideKeys ?? "[]") as (Rounded & { side: Side })[];
    return all.filter((k) => k.side === side);
  } catch {
    return [];
  }
}

/** A look box: an element of `kind`'s class for `side`, at a box of the face's own pixels. */
function piece(kind: string, side: Side, at: { x: number; y: number; w: number; h: number }): HTMLElement {
  const e = document.createElement("div");
  e.className = kind;
  e.dataset.side = side;
  e.style.left = `${String(at.x)}px`;
  e.style.top = `${String(at.y)}px`;
  e.style.width = `${String(at.w)}px`;
  e.style.height = `${String(at.h)}px`;
  return e;
}

/** What a face's last layout came from (its anchor's place, box and clip): laid out again only where that changed. */
const laidFrom = new WeakMap<HTMLElement, string>();

/** The look laid out on `root`: its echo's strips or rim's bands per side. */
export async function layOut(root: HTMLElement): Promise<void> {
  const anchor = anchorOf(root);
  const { echo, rim } = boxesOf(root);
  if (!anchor || !echo || !rim) return;
  const R = laidBoxOf(root);
  // a face not laid out (no size): nothing to lay out along
  if (R.width <= 0 || R.height <= 0 || root.offsetWidth <= 0) return;
  const clip = clipOf(root);
  const st = anchor.style;
  const key = [st.cssText, R.left, R.top, R.width, R.height, clip.left, clip.top, clip.right, clip.bottom].join("|");
  // already laid out from the same (and not emptied since: a box made again holds nothing)
  if (laidFrom.get(root) === key && (echo.hasChildNodes() || rim.hasChildNodes())) return;
  laidFrom.set(root, key);
  // the face's own pixels to the page's: its scale (the stage's size eases it) and origin
  const s = R.width / (root.offsetWidth || 1);
  const ox = R.left + root.clientLeft * s;
  const oy = R.top + root.clientTop * s;
  // a page-pixel box in a look box's own pixels (each zero-size at its container's corner: the face's for the echo, a
  // picture's box for the rim)
  const originOf = (e: HTMLElement) => {
    const b = laidBoxOf(e);
    return { x: b.left, y: b.top };
  };
  const inEcho = originOf(echo);
  const inRim = originOf(rim);
  const local = (b: Box, at = inEcho) => ({
    x: (b.left - at.x) / s,
    y: (b.top - at.y) / s,
    w: (b.right - b.left) / s,
    h: (b.bottom - b.top) / s,
  });
  const lx = Number.parseFloat(st.left) || 0;
  const ly = Number.parseFloat(st.top) || 0;
  const lw = Number.parseFloat(st.width) || 0;
  const lh = Number.parseFloat(st.height) || 0;
  const L = { left: ox + lx * s, top: oy + ly * s, right: ox + (lx + lw) * s, bottom: oy + (ly + lh) * s };
  const picture = /^url\("(.*)"\)$/.exec(st.backgroundImage.trim())?.[1]?.replace(/\\"/g, '"') ?? null;
  let o: Outline;
  let rimLuminance: Record<Side, number>;
  const [bw, bh] = pair(st.backgroundSize);
  const [bx, by] = pair(st.backgroundPosition);
  if (picture !== null) {
    const rows = await rowsOf(picture);
    if (!rows || rows.top < 0 || rows.width === 0) return;
    o = photoOutline(rows, { x: L.left + bx * s, y: L.top + by * s, scale: (bw / rows.width) * s });
    rimLuminance = rows.rim;
  } else {
    const [rt, , rb] = corners(st.borderRadius);
    o = boxOutline(L, rt * s, rb * s);
    const body = luminanceOf(getComputedStyle(root.querySelector("[data-drawn-fill]") ?? root).fill);
    rimLuminance = { left: body ?? 0.5, right: body ?? 0.5 };
  }
  const parts = [...root.querySelectorAll("[data-lcd], [data-sub-display], [data-key]")]
    .map((e) => laidBoxOf(e))
    .filter((b) => b.width > 0 && b.height > 0);
  const places = echoPlaces(roomOutside(o, clip), rimDepth(o, parts));
  const below: Element[] = [];
  const above: Element[] = [];
  for (const side of SIDES) {
    const place = places[side];
    if (place.at === "none") continue;
    if (picture === null) {
      // the drawn body's side: a strip its corner radius by 8 px, its corners the body's, stepped out round the keys on
      // that side
      const [t, , b] = corners(st.borderRadius);
      const w = Math.min(lw / 2, Math.max(t, b) + 8);
      const keys = place.at === "out" ? sideKeysOf(anchor, side) : [];
      for (const p of sidePieces({ x: lx, y: ly, w: lw, h: lh }, t, b, w, side, keys)) {
        const e = piece(place.at === "out" ? (styles.vibraSide ?? "") : (styles.vibraRimSide ?? ""), side, p);
        e.style.borderRadius = p.r.map((v) => `${String(v)}px`).join(" ");
        if (place.at === "rim") {
          e.dataset.ink = inkOf(rimLuminance[side]);
          e.style.setProperty("--vibra-rim", `${String(place.width / s)}px`);
          above.push(e);
        } else below.push(e);
      }
      continue;
    }
    const url = `url("${picture.replace(/"/g, '\\"')}")`;
    // the picture's corner, page pixels
    const pictureX = L.left + bx * s;
    const pictureY = L.top + by * s;
    for (const strip of edgeStrips(o, side, PHOTO_STRIPS)) {
      const box = stripBox(strip, side, ECHO_REACH, STRIP_IN);
      const origin = place.at === "out" ? inEcho : inRim;
      const at = local(box, origin);
      // the picture's place in the strip's pixels: it lines up with the picture exactly
      const px = (pictureX - origin.x) / s - at.x;
      const py = (pictureY - origin.y) / s - at.y;
      if (place.at === "out") {
        const e = piece(styles.vibraSlice ?? "", side, at);
        e.style.backgroundImage = url;
        e.style.backgroundSize = `${String(bw)}px ${String(bh)}px`;
        e.style.backgroundPosition = `${String(px)}px ${String(py)}px`;
        below.push(e);
        continue;
      }
      // the rim's two bands: the casing within the band's width of its edge (the picture's alpha less the same alpha
      // moved in by the width; each band its own mask)
      for (const [band, width] of [
        ["wide", place.width],
        ["near", Math.min(2.5, place.width)],
      ] as const) {
        const e = piece(styles.vibraRimBand ?? "", side, at);
        e.dataset.ink = inkOf(rimLuminance[side]);
        e.dataset.band = band;
        const dx = (side === "left" ? width : -width) / s;
        const mask: Record<string, string> = {
          image: `${url}, ${url}`,
          size: `${String(bw)}px ${String(bh)}px, ${String(bw)}px ${String(bh)}px`,
          position: `${String(px)}px ${String(py)}px, ${String(px + dx)}px ${String(py)}px`,
          repeat: "no-repeat, no-repeat",
        };
        for (const [k, v] of Object.entries(mask)) {
          e.style.setProperty(`mask-${k}`, v);
          e.style.setProperty(`-webkit-mask-${k}`, v);
        }
        e.style.setProperty("mask-composite", "subtract");
        e.style.setProperty("-webkit-mask-composite", "source-out");
        above.push(e);
      }
    }
  }
  echo.replaceChildren(...below);
  rim.replaceChildren(...above);
}

/** Marks `root` (`data-vibra`) while the motor runs and the look is wanted, its boxes present (`data-vibra-shown`) only
 *  while the motor or its fade runs, laid out as shown (`layOut`); `mounted`: the root is laid out and has its anchor, a
 *  picture's with its picture (the mark is set again then, from the motor's state at that moment). */
export function useVibraLook(root: RefObject<HTMLElement | null>, mounted: boolean): void {
  const motor = useApp((s) => s.vibra);
  const wanted = useApp((s) => s.vibraLook);
  useEffect(() => {
    const el = root.current;
    if (!mounted || !el) return;
    // the timer that drops the boxes once the fall has run; null while none waits
    let hide: ReturnType<typeof setTimeout> | null = null;
    const letGo = () => {
      hide = null;
      el.removeAttribute("data-vibra-shown");
    };
    const show = (on: boolean) => {
      if (wanted && on) {
        if (hide !== null) {
          clearTimeout(hide);
          hide = null;
        }
        if (!el.hasAttribute("data-vibra-shown")) {
          el.setAttribute("data-vibra-shown", "");
          // styled at rest's strength (0) before the mark, so the rise runs from it
          const box = boxesOf(el).echo;
          if (box) getComputedStyle(box).getPropertyValue("--vibra-alpha");
          layOut(el).catch(() => undefined);
        }
        el.setAttribute("data-vibra", "");
      } else {
        el.removeAttribute("data-vibra");
        if (el.hasAttribute("data-vibra-shown") && hide === null) hide = setTimeout(letGo, fallMs(el) + FALL_SLACK_MS);
      }
    };
    show(motor.on);
    const off = motor.listen(show);
    return () => {
      off();
      if (hide !== null) clearTimeout(hide);
      el.removeAttribute("data-vibra");
      el.removeAttribute("data-vibra-shown");
    };
  }, [root, mounted, motor, wanted]);
}
