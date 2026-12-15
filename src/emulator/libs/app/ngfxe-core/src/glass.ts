// SPDX-License-Identifier: MPL-2.0
// A monochrome display's size on the page: its cells are taller than wide (`FaceGlass.pitch`), and the core draws them a
// whole number of canvas pixels high where that is near their shape. The twin of `FaceGlass`'s rule for it
// (`ngfxe_app_proto::glass`, which says it), held to it by the cases the Rust writes (`./generated/glass-cases.json`,
// `cargo xtask gen ts`).

import type { Face, FaceGlass } from "./generated/protocol.ts";

/** How the phone's main display's glass looks, where it has a monochrome one. */
export function glassOf(face: { displays?: Face["displays"] }): FaceGlass | null {
  return face.displays?.[0]?.glass ?? null;
}

/** A cell's width and height, neither 0. */
function cell(glass: Pick<FaceGlass, "pitch">): [number, number] {
  return [Math.max(1, glass.pitch[0]), Math.max(1, glass.pitch[1])];
}

/** How many canvas pixels high a cell is at `scale` across, where a whole number is within a fortieth of its shape. */
export function glassCellRows(glass: Pick<FaceGlass, "pitch">, scale: number): number | null {
  const [w, h] = cell(glass);
  const exact = scale * h;
  const whole = Math.floor((2 * exact + w) / (2 * w));
  return whole > 0 && Math.abs(exact - whole * w) * 40 <= exact ? whole : null;
}

/** How many canvas pixels high `rows` rows of cells are at `scale` pixels a cell across. */
export function glassRows(glass: Pick<FaceGlass, "pitch">, rows: number, scale: number): number {
  const whole = glassCellRows(glass, scale);
  if (whole !== null) return rows * whole;
  const [w, h] = cell(glass);
  return Math.floor((2 * rows * scale * h + w) / (2 * w));
}

/** A display's size, canvas pixels: its cells `scale` pixels across, as high as their glass makes them (square without
 *  one). */
export function pictureSize(
  w: number,
  h: number,
  scale: number,
  glass: Pick<FaceGlass, "pitch"> | null,
): [number, number] {
  return [w * scale, glass === null ? h * scale : glassRows(glass, h, scale)];
}
