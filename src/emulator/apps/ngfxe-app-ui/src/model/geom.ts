// SPDX-License-Identifier: MPL-2.0
// Plane geometry for the page's own code: points and vectors, boxes in three spellings, and vector maths. A length is
// √(x² + y²) through `Math.sqrt`, as the Rust side computes it (`Math.hypot` can differ in the last bit). The skin's
// drawing keeps its own twin of the Rust maths (`./skin/ring.ts`).

/** A point or a vector, `[x, y]`. */
export type Pt = readonly [number, number];

/** A box by its corner and size. */
export interface XywhBox {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A box by its four edges. */
export interface Edges {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** A box by its least and greatest corners, `[x0, y0, x1, y1]`. */
export type Extent = [number, number, number, number];

export const add = (a: Pt, b: Pt): Pt => [a[0] + b[0], a[1] + b[1]];
export const sub = (a: Pt, b: Pt): Pt => [a[0] - b[0], a[1] - b[1]];
export const mul = (a: Pt, k: number): Pt => [a[0] * k, a[1] * k];
export const dot = (a: Pt, b: Pt): number => a[0] * b[0] + a[1] * b[1];
export const cross = (a: Pt, b: Pt): number => a[0] * b[1] - a[1] * b[0];
export const len = (a: Pt): number => Math.sqrt(a[0] * a[0] + a[1] * a[1]);
export const dist = (a: Pt, b: Pt): number => len(sub(a, b));
