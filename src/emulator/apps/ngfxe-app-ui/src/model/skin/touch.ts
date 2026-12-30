// SPDX-License-Identifier: MPL-2.0
// The keys under a finger: a fingertip is 7 to 10 mm across while a phone picture's keys at Fit are 5 to 7 mm (side
// keys 3 to 5 mm, the drawn phone's 1.2 mm), so for a coarse pointer each key's touch area is its outline grown (by at
// least `grow`, a small key to `least` across, at most `most`; an edge key `edge` outward), a point inside an outline
// is always that key's, and between grown areas the nearest key wins. Displays take no finger. The contact size
// (`PointerEvent.width/height`) widens reach by up to `contact`. A mouse keeps the exact outlines. CSS pixels, from
// millimetres by `./density.ts`.

import { contains, sceneHit, type Box, type Hit, type Scene, type SceneItem, type Shape } from "./scene";

/** A side of the phone's body. */
export type Edge = "left" | "right" | "top" | "bottom";

/** How far a finger reaches, CSS pixels of the scene. */
export interface Reach {
  grow: number;
  least: number;
  most: number;
  edge: number;
  /** How close to the body's edge a key's box must come to be a key on that edge. */
  near: number;
  /** The most the finger's contact widens the reach by. */
  contact: number;
}

/** The reach in millimetres: every key 2 mm round, a small one to 9 mm across but at most 4.5 mm round,
 *  an edge key 12 mm outward; an edge key within 2 mm of the body's edge; the contact at most 2 mm. */
export const REACH_MM: Reach = { grow: 2, least: 9, most: 4.5, edge: 12, near: 2, contact: 2 };

/** The reach at `perMm` CSS pixels a millimetre. */
export function reachOf(perMm: number): Reach {
  const k = perMm > 0 ? perMm : 96 / 25.4;
  return {
    grow: REACH_MM.grow * k,
    least: REACH_MM.least * k,
    most: REACH_MM.most * k,
    edge: REACH_MM.edge * k,
    near: REACH_MM.near * k,
    contact: REACH_MM.contact * k,
  };
}

/** A shape's bounding box. */
export function boxOf(s: Shape): Box {
  if ("rect" in s) return s.rect;
  if ("ellipse" in s) return s.ellipse;
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (const [x, y] of s.polygon) {
    x0 = Math.min(x0, x);
    y0 = Math.min(y0, y);
    x1 = Math.max(x1, x);
    y1 = Math.max(y1, y);
  }
  return Number.isFinite(x0) ? { x: x0, y: y0, w: x1 - x0, h: y1 - y0 } : { x: 0, y: 0, w: 0, h: 0 };
}

/** The distance from a point to a segment. */
function toSegment(x: number, y: number, ax: number, ay: number, bx: number, by: number): number {
  const dx = bx - ax;
  const dy = by - ay;
  const len = dx * dx + dy * dy;
  const t = len > 0 ? Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / len)) : 0;
  return Math.hypot(x - (ax + t * dx), y - (ay + t * dy));
}

/** Points along an ellipse's outline (enough that a chord strays under a hundredth of its radius from the curve). */
const ELLIPSE_STEPS = 64;

/** The distance from a point to a shape's outline: 0 inside it (by `contains`, the hit test's own rules). */
export function distanceTo(s: Shape, x: number, y: number): number {
  if (contains(s, x, y)) return 0;
  if ("rect" in s) {
    const { x: rx, y: ry, w, h } = s.rect;
    const [tl, tr, br, bl] = s.r ?? [0, 0, 0, 0];
    // a rounded corner's quarter: the distance to its arc
    const corner = (cx: number, cy: number, r: number) => Math.max(0, Math.hypot(x - cx, y - cy) - r);
    if (tl > 0 && x < rx + tl && y < ry + tl) return corner(rx + tl, ry + tl, tl);
    if (tr > 0 && x > rx + w - tr && y < ry + tr) return corner(rx + w - tr, ry + tr, tr);
    if (br > 0 && x > rx + w - br && y > ry + h - br) return corner(rx + w - br, ry + h - br, br);
    if (bl > 0 && x < rx + bl && y > ry + h - bl) return corner(rx + bl, ry + h - bl, bl);
    const dx = Math.max(rx - x, 0, x - (rx + w));
    const dy = Math.max(ry - y, 0, y - (ry + h));
    return Math.hypot(dx, dy);
  }
  if ("ellipse" in s) {
    const { x: ex, y: ey, w, h } = s.ellipse;
    const a = w / 2;
    const b = h / 2;
    const cx = ex + a;
    const cy = ey + b;
    let best = Infinity;
    let px = cx + a;
    let py = cy;
    for (let i = 1; i <= ELLIPSE_STEPS; i++) {
      const t = (2 * Math.PI * i) / ELLIPSE_STEPS;
      const qx = cx + a * Math.cos(t);
      const qy = cy + b * Math.sin(t);
      best = Math.min(best, toSegment(x, y, px, py, qx, qy));
      px = qx;
      py = qy;
    }
    return best;
  }
  const p = s.polygon;
  let best = Infinity;
  for (let i = 0, j = p.length - 1; i < p.length; j = i++) {
    const [ax, ay] = p[i] ?? [0, 0];
    const [bx, by] = p[j] ?? [0, 0];
    best = Math.min(best, toSegment(x, y, ax, ay, bx, by));
  }
  return best;
}

/** The edge of the body a key stands on: long and thin along it, its box within `near` of it (or out beyond it, a
 *  bump); null for a key inside the body. */
export function edgeOf(shape: Shape, body: Box, near: number): Edge | null {
  const b = boxOf(shape);
  const gaps: [Edge, number, boolean][] = [
    ["left", b.x - body.x, b.w <= 0.7 * b.h],
    ["right", body.x + body.w - (b.x + b.w), b.w <= 0.7 * b.h],
    ["top", b.y - body.y, b.h <= 0.7 * b.w],
    ["bottom", body.y + body.h - (b.y + b.h), b.h <= 0.7 * b.w],
  ];
  let best: Edge | null = null;
  let gap = near;
  for (const [edge, g, thin] of gaps) {
    if (thin && g <= gap) {
      best = edge;
      gap = g;
    }
  }
  return best;
}

/** Whether a point lies beyond the body's `edge`. */
function beyond(edge: Edge, body: Box, x: number, y: number): boolean {
  if (edge === "left") return x < body.x;
  if (edge === "right") return x >= body.x + body.w;
  if (edge === "top") return y < body.y;
  return y >= body.y + body.h;
}

/** Whether a point lies on one of an item's displays. */
function onScreen(item: SceneItem, x: number, y: number): boolean {
  return item.screens.some((s) => x >= s.box.x && y >= s.box.y && x < s.box.x + s.box.w && y < s.box.y + s.box.h);
}

/** Whether a point is past the side of a close up that a key's box stands at: past its end there is only glass, so any
 *  key at it, whatever its form, is the one a finger beside it means. */
function pastEnd(b: Box, body: Box, near: number, x: number): boolean {
  const right = body.x + body.w;
  return (x < body.x && b.x - body.x <= near) || (x >= right && right - (b.x + b.w) <= near);
}

/** How far a key's touch area reaches round its outline, at a point. */
function reachAt(shape: Shape, { body, view }: SceneItem, reach: Reach, x: number, y: number): number {
  const b = boxOf(shape);
  const round = Math.min(reach.most, Math.max(reach.grow, (reach.least - Math.min(b.w, b.h)) / 2));
  if (view === "close-up") return pastEnd(b, body, reach.near, x) ? Math.max(round, reach.edge) : round;
  const edge = edgeOf(shape, body, reach.near);
  return edge !== null && beyond(edge, body, x, y) ? Math.max(round, reach.edge) : round;
}

/** What a finger at a point of the scene presses: a key's own outline first, else the nearest key
 *  whose touch area holds the point; `contact`, the finger's contact's half size (CSS pixels, 0: unknown), widens the
 *  reach up to `reach.contact`. A move (another pose) is taken at its own outline only. */
export function touchHit(scene: Pick<Scene, "items">, x: number, y: number, reach: Reach, contact = 0): Hit | null {
  const exact = sceneHit(scene, x, y);
  if (exact !== null) return exact;
  const wide = Math.min(Math.max(contact, 0), reach.contact);
  let best: Hit | null = null;
  let bestD = Infinity;
  for (const item of scene.items) {
    if (onScreen(item, x, y)) return null;
    for (const p of item.places) {
      if (!("key" in p)) continue;
      const d = distanceTo(p.shape, x, y);
      if (d >= bestD || d > reachAt(p.shape, item, reach, x, y) + wide) continue;
      best = { device: item.device, key: p.key };
      bestD = d;
    }
  }
  return best;
}
