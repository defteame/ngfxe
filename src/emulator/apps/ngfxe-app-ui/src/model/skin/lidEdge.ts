// SPDX-License-Identifier: MPL-2.0
// Where a hand takes the lid of a phone that opens: a skin's picture has the place on the case (`Place`'s `move`), a
// strip along one of its edges, and the page takes the whole edge there, from that strip out past the case as far as a
// target is tall. Its sign, the handle, stands beside the middle of the strip (`../../features/phone/stage/LidEdge.tsx`).

import { caseBox, shapeBox, type Box, type Scene, type Shape } from "./scene";

/** The edge of the case that a place lies at. */
export type Side = "top" | "right" | "bottom" | "left";

/** A place that takes the phone to the pose `to`, lengths of its scene. */
export interface LidEdge {
  to: number;
  side: Side;
  /** What answers: a box, and in it the shapes that do. */
  box: Box;
  zone: [number, number][][];
  /** Its handle's box: the button beside the case (`./edgePills.ts`), else as large a one at the middle of the strip. */
  handle: Box;
}

/** How far past the case the edge answers, CSS pixels: a target's height. */
const REACH = 44;
/** The handle where the scene has no button for it, CSS pixels: how long and how thick it is, and how far off the case.
 */
const HANDLE = { long: 40, thick: 22, off: 2 } as const;
/** What the case rounds off at an edge's ends, a share of its shorter side. */
const ROUND = 0.025;

/** A shape's corners; of a round one, those of its box. */
function corners(s: Shape): [number, number][] {
  if ("polygon" in s) return s.polygon;
  const { x, y, w, h } = shapeBox(s);
  return [
    [x, y],
    [x + w, y],
    [x + w, y + h],
    [x, y + h],
  ];
}

/** The side of the case that a strip lies at: of the two along it, the nearer. */
export function sideOf(b: Box, body: Box): Side {
  const before = b.w > b.h ? b.y - body.y : b.x - body.x;
  const after = b.w > b.h ? body.y + body.h - b.y - b.h : body.x + body.w - b.x - b.w;
  return b.w > b.h ? (before < after ? "top" : "bottom") : before < after ? "left" : "right";
}

/** The edges of the lid in a scene, one for each move that its pictures place. */
export function lidEdges(scene: Pick<Scene, "items">): LidEdge[] {
  return scene.items.flatMap((item) =>
    item.places.flatMap((p) => {
      if (!("move" in p)) return [];
      const body = caseBox(item);
      const strip = corners(p.shape);
      const box = shapeBox(p.shape);
      const side = sideOf(box, body);
      const level = side === "top" || side === "bottom";
      const way = side === "right" || side === "bottom" ? 1 : -1;
      // along the edge, and out from it
      const along = ([x, y]: [number, number]) => (level ? x : y);
      const out = ([x, y]: [number, number]) => way * (level ? y : x);
      const point = (a: number, o: number): [number, number] => (level ? [a, way * o] : [way * o, a]);
      const edge = Math.max(...strip.map(out));
      // the strip's outer corners, and the ends of the case's edge, which the case rounds off
      const end = (sign: 1 | -1) => {
        const last = Math.max(...strip.map((c) => sign * along(c)));
        const o = Math.max(...strip.filter((c) => sign * along(c) > last - 1).map(out));
        return point(sign * last, o);
      };
      const round = ROUND * Math.min(body.w, body.h);
      const [from, to] = level ? [body.x, body.x + body.w] : [body.y, body.y + body.h];
      const far = edge + REACH;
      const zone: [number, number][][] = [
        strip,
        [point(from, edge - round), end(-1), end(1), point(to, edge - round), point(to, far), point(from, far)],
      ];
      const all = shapeBox({ polygon: zone.flat() });
      const at = along([box.x + box.w / 2, box.y + box.h / 2]);
      const { long, thick, off } = HANDLE;
      const handle =
        p.pill?.box ??
        shapeBox({ polygon: [point(at - long / 2, edge + off), point(at + long / 2, edge + off + thick)] });
      return [{ to: p.move, side, box: all, zone, handle }];
    }),
  );
}
