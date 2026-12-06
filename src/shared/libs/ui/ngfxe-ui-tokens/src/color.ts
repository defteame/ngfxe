// SPDX-License-Identifier: MPL-2.0
// Colours as the checks read them: a theme's value parsed (`oklch()`, `oklab()`, `rgb()`, `#hex`, `white`, `black`,
// `transparent`, `color-mix(in oklab, …)`, another token by `var()`) into OKLab with alpha, then judged: its chroma,
// its relative luminance and two colours' contrast (WCAG 2). The sRGB transfer, luminance and contrast also take plain
// channels, for pages that measure pixels. A colour that cannot be read is reported, never guessed.

/** A colour in OKLab, with its alpha (0..1). */
export interface Lab {
  l: number;
  a: number;
  b: number;
  alpha: number;
}

/** A value that names another token (`var(--x)` or `var(--x, fallback)`): its name, else null. */
function varName(v: string): string | null {
  const m = /^var\(\s*(--[\w-]+)\s*(?:,[^)]*)?\)$/.exec(v.trim());
  return m?.[1] ?? null;
}

/** An sRGB channel (0..1, gamma-encoded) in linear light; not clamped. */
export function srgbToLinear(c: number): number {
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

/** A channel in linear light as sRGB (0..1, gamma-encoded); not clamped. */
export function linearToSrgb(c: number): number {
  return c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055;
}

/** WCAG 2's relative luminance of an sRGB colour, each channel 0..1 (gamma-encoded). */
export function luminanceRgb(r: number, g: number, b: number): number {
  return 0.2126 * srgbToLinear(r) + 0.7152 * srgbToLinear(g) + 0.0722 * srgbToLinear(b);
}

/** WCAG 2's contrast ratio of two relative luminances. */
function ratio(x: number, y: number): number {
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** WCAG 2's contrast ratio of two opaque sRGB colours, each `[r, g, b]` 0..1 (gamma-encoded). */
export function contrastRgb(a: readonly [number, number, number], b: readonly [number, number, number]): number {
  return ratio(luminanceRgb(...a), luminanceRgb(...b));
}

/** Linear sRGB to OKLab (Björn Ottosson's matrices). */
export function linearToLab(r: number, g: number, b: number, alpha = 1): Lab {
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return {
    l: 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    a: 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    b: 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    alpha,
  };
}

/** OKLab to linear sRGB (unclamped). */
export function labToLinear(c: Lab): [number, number, number] {
  const l = (c.l + 0.3963377774 * c.a + 0.2158037573 * c.b) ** 3;
  const m = (c.l - 0.1055613458 * c.a - 0.0638541728 * c.b) ** 3;
  const s = (c.l - 0.0894841775 * c.a - 1.291485548 * c.b) ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ];
}

/** A colour in sRGB, 0..255 a channel (clamped), as a `#rrggbb` string. */
export function toHex(c: Lab): string {
  return `#${labToLinear(c)
    .map((v) =>
      Math.round(Math.min(1, Math.max(0, linearToSrgb(v))) * 255)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;
}

/** Its chroma: the distance from grey in OKLab. */
export function chroma(c: Lab): number {
  return Math.hypot(c.a, c.b);
}

/** WCAG 2's relative luminance (of the opaque colour). */
export function luminance(c: Lab): number {
  const [r, g, b] = labToLinear(c).map((v) => Math.min(1, Math.max(0, linearToSrgb(v))));
  return luminanceRgb(r ?? 0, g ?? 0, b ?? 0);
}

/** `top` laid over `under` (its alpha) as a browser composites: in gamma-encoded sRGB, each channel clamped first. */
export function over(top: Lab, under: Lab): Lab {
  if (top.alpha >= 1) return top;
  const enc = (c: Lab) => labToLinear(c).map((v) => linearToSrgb(Math.min(1, Math.max(0, v))));
  const t = enc(top);
  const u = enc(under);
  const mix = t.map((v, i) => srgbToLinear(v * top.alpha + (u[i] ?? 0) * (1 - top.alpha))) as [number, number, number];
  return linearToLab(...mix, 1);
}

/** WCAG 2's contrast ratio of two opaque colours. */
export function contrast(a: Lab, b: Lab): number {
  return ratio(luminance(a), luminance(b));
}

function num(s: string, percentOf = 1): number {
  const t = s.trim();
  return t.endsWith("%") ? (Number(t.slice(0, -1)) / 100) * percentOf : Number(t);
}

/** CIE Lab's `l` (0–100), `a`, `b` (D50, as CSS's `lab()` and `lch()` have them) as OKLab.
 *
 *  The colour space and its conversion are CSS Color Module Level 4's (W3C), its sections on Lab and LCh and on
 *  converting between colour spaces, and the sample code it gives: Lab to XYZ against the D50 white (`κ` = 24389/27,
 *  `ε` = 216/24389, the white 0.3457/0.3585 in xy); XYZ from D50 to D65 by Bradford's chromatic adaptation (its
 *  matrix as the spec rounds it); XYZ (D65) to linear sRGB by the spec's matrix; then OKLab ([`linearToLab`]). An LCh
 *  colour is its Lab, `a` = C·cos h, `b` = C·sin h. */
function cieLabToOklab(l: number, a: number, b: number, alpha: number): Lab {
  const k = 24389 / 27;
  const e = 216 / 24389;
  const fy = (l + 16) / 116;
  const fx = fy + a / 500;
  const fz = fy - b / 200;
  const x = (fx ** 3 > e ? fx ** 3 : (116 * fx - 16) / k) * (0.3457 / 0.3585);
  const y = l > k * e ? fy ** 3 : l / k;
  const z = (fz ** 3 > e ? fz ** 3 : (116 * fz - 16) / k) * ((1 - 0.3457 - 0.3585) / 0.3585);
  const x65 = 0.955473421488075 * x - 0.02309845494876471 * y + 0.06325924320057072 * z;
  const y65 = -0.0283697093338637 * x + 1.0099953980813041 * y + 0.021041441191917323 * z;
  const z65 = 0.012314014864481998 * x - 0.020507649298898964 * y + 1.330365926242124 * z;
  return linearToLab(
    3.2409699419045226 * x65 - 1.537383177570094 * y65 - 0.4986107602930034 * z65,
    -0.9692436362808796 * x65 + 1.8759675015077202 * y65 + 0.04155505740717559 * z65,
    0.05563007969699366 * x65 - 0.20397695888897652 * y65 + 1.0569715142428786 * z65,
    alpha,
  );
}

/** The arguments of a colour function, `a b c / alpha` or `a, b, c, alpha`. */
function args(body: string): { parts: string[]; alpha: number } {
  const [main = "", alpha] = body.split("/");
  const parts = main
    .trim()
    .split(/[\s,]+/)
    .filter(Boolean);
  const comma = main.includes(",") && parts.length === 4 ? parts.pop() : undefined;
  const a = alpha ?? comma;
  return { parts, alpha: a === undefined ? 1 : num(a) };
}

/** Splits a function's arguments at its top-level commas. */
function topLevel(body: string): string[] {
  const out: string[] = [];
  let depth = 0;
  let from = 0;
  for (let i = 0; i < body.length; i++) {
    const ch = body[i];
    if (ch === "(") depth++;
    else if (ch === ")") depth--;
    else if (ch === "," && depth === 0) {
      out.push(body.slice(from, i).trim());
      from = i + 1;
    }
  }
  out.push(body.slice(from).trim());
  return out;
}

/**
 * A value read as a colour: `resolve` gives another token's value (its name with its dashes), for `var()`. Null where
 * it is no colour this reads (a gradient, a keyword it does not know, a token it cannot find).
 */
export function parseColour(value: string, resolve: (name: string) => string | undefined, depth = 0): Lab | null {
  if (depth > 16) return null;
  const v = value.trim();
  const ref = varName(v);
  if (ref !== null) {
    const next = resolve(ref);
    return next === undefined ? null : parseColour(next, resolve, depth + 1);
  }
  if (v === "transparent") return { l: 0, a: 0, b: 0, alpha: 0 };
  if (v === "white") return { l: 1, a: 0, b: 0, alpha: 1 };
  if (v === "black") return { l: 0, a: 0, b: 0, alpha: 1 };
  const hex = /^#([0-9a-f]{3,8})$/i.exec(v);
  if (hex) {
    let h = hex[1] ?? "";
    if (h.length <= 4) h = Array.from(h, (c) => c + c).join("");
    const n = (i: number) => parseInt(h.slice(i, i + 2), 16) / 255;
    return linearToLab(srgbToLinear(n(0)), srgbToLinear(n(2)), srgbToLinear(n(4)), h.length === 8 ? n(6) : 1);
  }
  const fn = /^([a-z-]+)\((.*)\)$/is.exec(v);
  if (!fn) return null;
  const name = (fn[1] ?? "").toLowerCase();
  const body = fn[2] ?? "";
  if (name === "oklch") {
    const { parts, alpha } = args(body);
    const [l = "0", c = "0", h = "0"] = parts;
    const rad = (num(h) * Math.PI) / 180;
    return { l: num(l), a: num(c, 0.4) * Math.cos(rad), b: num(c, 0.4) * Math.sin(rad), alpha };
  }
  if (name === "oklab") {
    const { parts, alpha } = args(body);
    const [l = "0", a = "0", b = "0"] = parts;
    return { l: num(l), a: num(a, 0.4), b: num(b, 0.4), alpha };
  }
  // CIE Lab and its LCh: what a release build's stylesheet holds where the tokens said oklch (its minifier writes them
  // so, a hex before each for a browser without them)
  if (name === "lab") {
    const { parts, alpha } = args(body);
    const [l = "0", a = "0", b = "0"] = parts;
    return cieLabToOklab(num(l, 100), num(a, 125), num(b, 125), alpha);
  }
  if (name === "lch") {
    const { parts, alpha } = args(body);
    const [l = "0", c = "0", h = "0"] = parts;
    if (l.trim() === "from") return null;
    const rad = (num(h) * Math.PI) / 180;
    return cieLabToOklab(num(l, 100), num(c, 150) * Math.cos(rad), num(c, 150) * Math.sin(rad), alpha);
  }
  if (name === "rgb" || name === "rgba") {
    const { parts, alpha } = args(body);
    const [r = "0", g = "0", b = "0"] = parts;
    return linearToLab(
      srgbToLinear(num(r, 255) / 255),
      srgbToLinear(num(g, 255) / 255),
      srgbToLinear(num(b, 255) / 255),
      alpha,
    );
  }
  if (name === "color-mix") {
    const [space = "", one = "", two = ""] = topLevel(body);
    if (space.replace(/\s+/g, " ") !== "in oklab") return null;
    const side = (s: string) => {
      const m = /^(.*?)(?:\s+([\d.]+)%)?$/s.exec(s.trim());
      return { colour: m?.[1] ?? s, share: m?.[2] === undefined ? undefined : Number(m[2]) / 100 };
    };
    const p = side(one);
    const q = side(two);
    const pc = parseColour(p.colour, resolve, depth + 1);
    const qc = parseColour(q.colour, resolve, depth + 1);
    if (pc === null || qc === null) return null;
    const ps = p.share ?? (q.share === undefined ? 0.5 : 1 - q.share);
    const qs = q.share ?? 1 - ps;
    // premultiplied by alpha, as CSS mixes
    const alpha = pc.alpha * ps + qc.alpha * qs;
    const pre = (k: "l" | "a" | "b") => (alpha === 0 ? 0 : (pc[k] * pc.alpha * ps + qc[k] * qc.alpha * qs) / alpha);
    return { l: pre("l"), a: pre("a"), b: pre("b"), alpha };
  }
  return null;
}
