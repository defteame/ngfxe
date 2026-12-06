// SPDX-License-Identifier: MPL-2.0
// An `ngfxe.skin/5` outline as the editor's scenes read it from a saved package (`./skin-editor-scenes.mjs`): its
// points (a corner `[x, y]`, a rounded corner `[x, y, r]` or a curve point `{at, in?, out?, smooth?}`); the ring drawn
// by the format's rules (docs/formats/skin.md, "Drawing": lines and cubics, a rounded corner one circular cubic) into
// SVG path text a page can measure; the smooth rule that gives a point its handles; a rounded corner written as its two
// tangent points; a mirror's map. It is written apart from the editor's drawing code, so a scene holds the editor to
// the format's text, not to itself. Plain arithmetic, for node and a page alike.

/** A point read: where it is, its handles (offsets from `at`, null where absent), its radius (0: none), whether it asks
 *  to be kept smooth, and its kind as the editor names it: `corner`, `rounded`, `smooth` or `curve`. */
export function pointOf(p) {
  if (Array.isArray(p)) {
    const r = p.length > 2 ? Number(p[2]) : 0;
    return {
      at: [Number(p[0]), Number(p[1])],
      in: null,
      out: null,
      r,
      smooth: false,
      kind: r > 0 ? "rounded" : "corner",
    };
  }
  const h = (v) => (Array.isArray(v) && (v[0] !== 0 || v[1] !== 0) ? [Number(v[0]), Number(v[1])] : null);
  const at = [Number(p.at[0]), Number(p.at[1])];
  const [i, o] = [h(p.in), h(p.out)];
  const smooth = p.smooth === true;
  // a curve point with no handle is a corner, however it is written
  const kind = i === null && o === null ? "corner" : smooth ? "smooth" : "curve";
  return { at, in: i, out: o, r: 0, smooth, kind };
}

/** Whether `ring` is an outline of /5 (a list of points) rather than anything else a scene may find there. */
export const isRing = (ring) =>
  Array.isArray(ring) &&
  ring.length >= 3 &&
  ring.every((p) => Array.isArray(p) || (p !== null && typeof p === "object" && Array.isArray(p.at)));

const sub = (a, b) => [a[0] - b[0], a[1] - b[1]];
const add = (a, b) => [a[0] + b[0], a[1] + b[1]];
const mul = (a, k) => [a[0] * k, a[1] * k];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1];
const cross = (a, b) => a[0] * b[1] - a[1] * b[0];
const len = (a) => Math.sqrt(a[0] * a[0] + a[1] * a[1]);
const unit = (a) => {
  const l = len(a);
  return l === 0 ? [0, 0] : [a[0] / l, a[1] / l];
};

/** A rounded corner's construction (the format's rule 2): P with radius `r`, `before` and `after` its neighbours'
 *  positions. How far the rounding reaches along each side (`t`), its handle's length (`h`), the two sides' unit
 *  directions, and the cubic: from `from` by `c1` and `c2` to `to`. */
export function roundedCorner(before, P, after, r) {
  const u = unit(sub(P, before));
  const v = unit(sub(after, P));
  const uv = dot(u, v);
  const t = (r * Math.abs(cross(u, v))) / (1 + uv);
  const h = ((4 / 3) * r * Math.sqrt((1 - uv) / 2)) / (1 + Math.sqrt((1 + uv) / 2));
  return {
    t,
    h,
    u,
    v,
    from: sub(P, mul(u, t)),
    c1: sub(P, mul(u, t - h)),
    c2: add(P, mul(v, t - h)),
    to: add(P, mul(v, t)),
  };
}

/** A ring's drawing: its sides in order, each `{ from, to }` with a cubic's `c1`, `c2` (none for a straight side), the
 *  rounded corners' cubics in place (`corner: i`), in picture pixels. */
export function ringSides(ring) {
  const pts = ring.map(pointOf);
  const n = pts.length;
  const corner = pts.map((p, i) =>
    p.r > 0 ? roundedCorner(pts[(i - 1 + n) % n].at, p.at, pts[(i + 1) % n].at, p.r) : null,
  );
  const exitOf = (i) => corner[i]?.to ?? pts[i].at;
  const entryOf = (i) => corner[i]?.from ?? pts[i].at;
  const sides = [];
  for (let i = 0; i < n; i++) {
    const j = (i + 1) % n;
    const [a, b] = [pts[i], pts[j]];
    if (a.out !== null || b.in !== null) {
      sides.push({ side: i, from: a.at, c1: add(a.at, a.out ?? [0, 0]), c2: add(b.at, b.in ?? [0, 0]), to: b.at });
    } else {
      sides.push({ side: i, from: exitOf(i), to: entryOf(j) });
    }
    const c = corner[j];
    if (c !== null) sides.push({ corner: j, from: c.from, c1: c.c1, c2: c.c2, to: c.to });
  }
  return sides;
}

/** A number in path text, to a millionth of a pixel. */
const num = (v) => String(Math.round(v * 1e6) / 1e6);
const pt = (p) => `${num(p[0])} ${num(p[1])}`;

/** A ring's SVG path text (`M`, `L`, `C`, `Z`), drawn by the format's rules, for a page to measure. */
export function ringPath(ring) {
  const sides = ringSides(ring);
  const parts = [`M ${pt(sides[0].from)}`];
  for (const s of sides) parts.push(s.c1 === undefined ? `L ${pt(s.to)}` : `C ${pt(s.c1)} ${pt(s.c2)} ${pt(s.to)}`);
  parts.push("Z");
  return parts.join(" ");
}

/** The smooth rule (the editor's, wherever it gives a point handles from its neighbours): the tangent of the circle
 *  through `A`, `P` and `C`, the out-handle `t · (2/3)·c / (1 + max(t·w, 0))` and the in-handle
 *  `−t · (2/3)·a / (1 + max(t·u, 0))`, as offsets from `P`. */
export function smoothHandles(A, P, C) {
  const a = len(sub(P, A));
  const c = len(sub(C, P));
  const u = unit(sub(P, A));
  const w = unit(sub(C, P));
  const t = unit(add(mul(u, c), mul(w, a)));
  return {
    in: mul(t, (-(2 / 3) * a) / (1 + Math.max(dot(t, u), 0))),
    out: mul(t, ((2 / 3) * c) / (1 + Math.max(dot(t, w), 0))),
  };
}

/** A rounded corner written as its two tangent points (what an edit that puts a curve beside it writes): `P − t·u` with
 *  an out-handle `h·u`, and `P + t·v` with an in-handle `−h·v`. */
export function tangentPoints(before, P, after, r) {
  const c = roundedCorner(before, P, after, r);
  return [
    { at: c.from, out: mul(c.u, c.h) },
    { at: c.to, in: mul(c.v, -c.h) },
  ];
}

/** How far a point's two handles stand from one line, degrees (0: in line; null where it has not both). */
export function kinkDeg(p) {
  const q = pointOf(p);
  if (q.in === null || q.out === null) return null;
  const c = Math.max(-1, Math.min(1, dot(unit(mul(q.in, -1)), unit(q.out))));
  return (Math.acos(c) * 180) / Math.PI;
}

/** The mirror across the axis through `from` and `to` (picture pixels): a position mapped, and a handle (an offset)
 *  mapped as its tip less its point. */
export function mirrorOf(from, to) {
  const d = unit(sub(to, from));
  const at = (p) => {
    const q = sub(p, from);
    const k = dot(q, d);
    return add(from, sub(mul(d, 2 * k), q));
  };
  const offset = (h) => sub(mul(d, 2 * dot(h, d)), h);
  return { at, offset };
}

/** How far apart two positions are, pixels. */
export const gap = (a, b) => len(sub(a, b));

/** The outlines of a view by name, for either schema: /5's `keys[]` (`{key, outline}`), `caps[]` (named by their keys
 *  joined with `_`), `lights[]` and `moves[]` (`to`); /4's `keys.outlines[]` (`{key, path}`) as path text, so a scene
 *  that needs no ring points runs on both. Each `{ kind, name, ring, d }`: `ring` the /5 points (null on /4), `d` the
 *  path text a page measures. */
export function outlinesOf(view) {
  const out = [];
  const of = (kind, name, outline) =>
    out.push({ kind, name, ring: isRing(outline) ? outline : null, d: isRing(outline) ? ringPath(outline) : null });
  if (Array.isArray(view?.keys)) for (const k of view.keys) of("key", k.key, k.outline);
  for (const k of view?.keys?.outlines ?? []) out.push({ kind: "key", name: k.key, ring: null, d: k.path ?? null });
  for (const c of Array.isArray(view?.caps) ? view.caps : []) of("cap", (c.keys ?? []).join("_"), c.outline);
  for (const l of Array.isArray(view?.lights) ? view.lights : []) of("light", l.light, l.outline);
  for (const m of Array.isArray(view?.moves) ? view.moves : []) of("move", m.to, m.outline);
  return out;
}

/** A manifest's view: /5's `looks[look].views` (by `side` and `pose`), else /4's `skins[look].views` (by `side`); the
 *  first look by default. Returned with the schema it was read under (`5` or `4`). */
export function viewOf(manifest, { look = 0, side = "front", pose = null } = {}) {
  const five = Array.isArray(manifest?.looks);
  const looks = five ? manifest.looks : (manifest?.skins ?? []);
  const l = typeof look === "number" ? looks[look] : looks.find((x) => x.id === look);
  const posed = (v) => pose === null || v.pose === pose || (Array.isArray(v.pose) && v.pose.includes(pose));
  const view = (l?.views ?? []).find((v) => v.side === side && posed(v)) ?? null;
  return { view, schema: five ? 5 : 4 };
}
