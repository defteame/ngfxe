// SPDX-License-Identifier: MPL-2.0
// The stage's halo drawn pixel by pixel (`./haloCanvas.ts` draws it): the sheet's gradient halo (`.stage-halo`,
// `globals.css`) computed per device pixel and dithered before its 8 bits. Drawn by the compositor, the gradient halo
// is a layer of 8-bit steps over the stage's dither, which passes through that layer's blend whole and never dithers
// it, so the steps showed as rings on the light stage. Here the same halo (four zones' lights round one conic gradient,
// eased between neighbours, under one radial fall) gets noise on each channel before rounding: two blue-noise
// thresholds (`../../../model/screen/dither.ts`'s tile, and itself half a tile along), summing to a triangular ±1 level
// noise whose rounding keeps the mean at every level, with no long runs.

/** The halo's radial fall: its opacity at each fraction of the ellipse's reach, as the sheet's mask has it. */
export const HALO_FALL: readonly (readonly [number, number])[] = [
  [0, 1],
  [0.36, 1],
  [0.44, 0.94],
  [0.52, 0.8],
  [0.61, 0.62],
  [0.7, 0.43],
  [0.79, 0.26],
  [0.87, 0.13],
  [0.93, 0.05],
  [0.97, 0.015],
  [1, 0],
];

/** The conic gradient's steps between two zones' lights, the next one's share at each quarter of the way, as the
 *  sheet's halo has them (a smooth step: no crease along an axis). */
export const HALO_EASE: readonly (readonly [number, number])[] = [
  [0, 0],
  [0.25, 0.156],
  [0.5, 0.5],
  [0.75, 0.844],
  [1, 1],
];

/** The side of the blue-noise tile the thresholds come from. */
export const NOISE_SIDE = 16;

/** A colour as the browser computes an `oklab(L a b / A)` (`A` 1 where omitted): `[L·A, a·A, b·A, A]`, premultiplied as
 *  the gradients mix them; null for anything else. */
export function premultipliedOklab(computed: string): [number, number, number, number] | null {
  const m = /^oklab\(\s*([-\d.e]+)\s+([-\d.e]+)\s+([-\d.e]+)\s*(?:\/\s*([-\d.e]+%?)\s*)?\)$/.exec(computed.trim());
  if (!m) return null;
  const l = Number(m[1]);
  const a = Number(m[2]);
  const b = Number(m[3]);
  const al = m[4] === undefined ? 1 : m[4].endsWith("%") ? Number(m[4].slice(0, -1)) / 100 : Number(m[4]);
  if (![l, a, b, al].every(Number.isFinite)) return null;
  return [l * al, a * al, b * al, al];
}

const f = (v: number) => (Number.isInteger(v) ? `${String(v)}.0` : String(v));

/** A piecewise-linear function of `x` through `points`, as GLSL. */
function linear(name: string, points: readonly (readonly [number, number])[]): string {
  const lines = [`float ${name}(float x) {`];
  for (let i = 1; i < points.length; i++) {
    const [x0, y0] = points[i - 1] ?? [0, 0];
    const [x1, y1] = points[i] ?? [0, 0];
    lines.push(`  if (x < ${f(x1)}) return ${f(y0)} + (x - ${f(x0)}) * ${f((y1 - y0) / (x1 - x0))};`);
  }
  lines.push(`  return ${f(points[points.length - 1]?.[1] ?? 0)};`, "}");
  return lines.join("\n");
}

/** The vertex shader: one triangle over the whole canvas. */
export const VERTEX = `attribute vec2 p;
void main() { gl_Position = vec4(p, 0.0, 1.0); }`;

/** The fragment shader: each pixel's light, premultiplied, its noise added before the 8 bits (less below one level, so
 *  a zero channel stays zero). The zones' lights are premultiplied Oklab (`premultipliedOklab`), mixed as the gradients
 *  mix them. */
export const FRAGMENT = `precision highp float;
uniform vec2 uSize;
uniform vec4 uTop;
uniform vec4 uRight;
uniform vec4 uBottom;
uniform vec4 uLeft;
uniform sampler2D uNoise;
${linear("fall", HALO_FALL)}
${linear("ease", HALO_EASE)}
vec4 zone(float i) {
  if (i < 0.5) return uTop;
  if (i < 1.5) return uRight;
  if (i < 2.5) return uBottom;
  return uLeft;
}
float threshold(vec2 at) {
  return (texture2D(uNoise, at / ${f(NOISE_SIDE)}).r * 255.0 + 0.5) / 256.0;
}
vec3 srgb(vec3 lab) {
  float l = lab.x + 0.3963377774 * lab.y + 0.2158037573 * lab.z;
  float m = lab.x - 0.1055613458 * lab.y - 0.0638541728 * lab.z;
  float s = lab.x - 0.0894841775 * lab.y - 1.2914855480 * lab.z;
  l = l * l * l;
  m = m * m * m;
  s = s * s * s;
  vec3 c = clamp(vec3(
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s), 0.0, 1.0);
  return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c));
}
void main() {
  vec2 d = vec2(gl_FragCoord.x, uSize.y - gl_FragCoord.y) - uSize * 0.5;
  float reach = fall(length(d / (uSize * 0.5)));
  float turn = atan(d.x, -d.y);
  if (turn < 0.0) turn += 6.2831853072;
  float q = turn / 1.5707963268;
  float i = floor(q);
  vec4 c = mix(zone(i), zone(mod(i + 1.0, 4.0)), ease(q - i));
  float alpha = c.a * reach;
  vec3 rgb = c.a > 0.0 ? srgb(c.rgb / c.a) : vec3(0.0);
  vec2 at = floor(gl_FragCoord.xy) + 0.5;
  float n = threshold(at) + threshold(at + ${f(NOISE_SIDE / 2)}) - 1.0;
  vec4 v = vec4(rgb * alpha, alpha) * 255.0;
  gl_FragColor = floor(v + 0.5 + n * clamp(v, 0.0, 1.0)) / 255.0;
}`;
