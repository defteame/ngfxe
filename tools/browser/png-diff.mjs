// SPDX-License-Identifier: MPL-2.0
// Two pictures of one screen compared pixel by pixel, as the shot matrix and the other shot scripts compare a run with
// its baseline: a pixel differs where its colour moved more than a threshold (pixelmatch's YIQ distance) and it is
// not an anti-aliased edge's pixel (which moves between two drawings of one edge); a picture of the moves (red where
// the drawing changed, yellow where an edge moved, the rest a faint grey); and `differsBelow`, the threshold under
// which the pictures would differ.

/** The YIQ distance's square at the largest colour move (black to white): a threshold `t` allows `MAX_DELTA * t²`. */
export const MAX_DELTA = 35215;

/** pixelmatch's colour distance (YIQ), squared, of two RGBA pixels. */
export function delta(a, i, b, j) {
  const y = (r, g, bl) => r * 0.29889531 + g * 0.58662247 + bl * 0.11448223;
  const ii = (r, g, bl) => r * 0.59597799 - g * 0.2741761 - bl * 0.32180189;
  const q = (r, g, bl) => r * 0.21147017 - g * 0.52261711 + bl * 0.31114694;
  const [r1, g1, b1] = [a[i], a[i + 1], a[i + 2]];
  const [r2, g2, b2] = [b[j], b[j + 1], b[j + 2]];
  const dy = y(r1, g1, b1) - y(r2, g2, b2);
  const di = ii(r1, g1, b1) - ii(r2, g2, b2);
  const dq = q(r1, g1, b1) - q(r2, g2, b2);
  return 0.5053 * dy * dy + 0.299 * di * di + 0.1957 * dq * dq;
}

/** A pixel's brightness (YIQ's Y). */
const brightness = (px, i) => px[i] * 0.29889531 + px[i + 1] * 0.58662247 + px[i + 2] * 0.11448223;

/** The pixel at (x, y) and its neighbours' bounds, and whether it stands at the picture's edge. */
function around(x, y, w, h) {
  const [x0, y0, x2, y2] = [Math.max(x - 1, 0), Math.max(y - 1, 0), Math.min(x + 1, w - 1), Math.min(y + 1, h - 1)];
  return { x0, y0, x2, y2, edge: x === x0 || x === x2 || y === y0 || y === y2 };
}

/** Whether the pixel at (x, y) has three or more neighbours of its very colour (one fewer at the picture's edge). */
function flat(img, x, y) {
  const { x0, y0, x2, y2, edge } = around(x, y, img.w, img.h);
  const i = (y * img.w + x) * 4;
  let same = edge ? 1 : 0;
  for (let nx = x0; nx <= x2; nx++)
    for (let ny = y0; ny <= y2; ny++) {
      if (nx === x && ny === y) continue;
      const j = (ny * img.w + nx) * 4;
      if ([0, 1, 2, 3].every((k) => img.px[i + k] === img.px[j + k]) && ++same > 2) return true;
    }
  return false;
}

/** Whether the pixel at (x, y) of `img` is an anti-aliased edge's — V. Vysniauskas's test ("Anti-aliased pixel and
 *  intensity slope detector", 2009), as pixelmatch makes it: at most two of its neighbours as bright as it, a darker and
 *  a brighter one among them, and the darkest or the brightest on flat colour in both pictures. Such a pixel moves
 *  between two drawings of one edge; it is not the drawing changed. */
export function antialiased(img, x, y, other) {
  const { x0, y0, x2, y2, edge } = around(x, y, img.w, img.h);
  const b = brightness(img.px, (y * img.w + x) * 4);
  let same = edge ? 1 : 0;
  let [min, max, minAt, maxAt] = [0, 0, null, null];
  for (let nx = x0; nx <= x2; nx++)
    for (let ny = y0; ny <= y2; ny++) {
      if (nx === x && ny === y) continue;
      const d = b - brightness(img.px, (ny * img.w + nx) * 4);
      if (d === 0) {
        if (++same > 2) return false;
      } else if (d < min) [min, minAt] = [d, [nx, ny]];
      else if (d > max) [max, maxAt] = [d, [nx, ny]];
    }
  if (minAt === null || maxAt === null) return false;
  return (flat(img, ...minAt) && flat(other, ...minAt)) || (flat(img, ...maxAt) && flat(other, ...maxAt));
}

/**
 * Two pictures of one size (`pngPixels`'s `{ w, h, px }`) compared at `threshold` (0.1 is pixelmatch's), the pixels
 * `masked(x, y)` names left out: `n` the pixels that moved past it and are no anti-aliased edge's, `aa` the edges'
 * that did, `out` the picture of the moves (RGBA), `moves` the distance of every non-edge pixel that moved at all.
 */
export function pixelDiff(a, c, { threshold = 0.1, masked = () => false } = {}) {
  if (a.w !== c.w || a.h !== c.h) throw new Error(`pixelDiff: ${a.w}×${a.h} against ${c.w}×${c.h}`);
  const max = MAX_DELTA * threshold * threshold;
  const out = Buffer.alloc(a.w * a.h * 4);
  let [n, aa] = [0, 0];
  const moves = [];
  for (let y = 0; y < a.h; y++)
    for (let x = 0; x < a.w; x++) {
      const i = (y * a.w + x) * 4;
      const grey = Math.round(255 - 0.1 * (255 - (a.px[i] * 0.3 + a.px[i + 1] * 0.59 + a.px[i + 2] * 0.11)));
      // red where the drawing changed; yellow, and not counted, where an anti-aliased edge's pixel moved
      let mark = null;
      const d = masked(x, y) ? 0 : delta(a.px, i, c.px, i);
      if (d > 0) {
        const edge = antialiased(a, x, y, c) || antialiased(c, x, y, a);
        if (!edge) moves.push(d);
        if (d > max) {
          if (edge) aa++;
          else n++;
          mark = edge ? [255, 200, 0] : [255, 0, 0];
        }
      }
      [out[i], out[i + 1], out[i + 2]] = mark ?? [grey, grey, grey];
      out[i + 3] = 255;
    }
  return { n, aa, out, moves };
}

/** The threshold under which a comparison's `moves` would leave more than `pixels` differing (floored to 4 places),
 *  null where no more than `pixels` moved at all. */
export function differsBelow(moves, pixels) {
  const sorted = Float64Array.from(moves).sort();
  return sorted.length > pixels
    ? Math.floor(Math.sqrt(sorted[sorted.length - 1 - pixels] / MAX_DELTA) * 1e4) / 1e4
    : null;
}
