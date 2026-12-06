// SPDX-License-Identifier: MPL-2.0
// The stage's halo on its own canvas (`./haloShader.ts`: why, and the drawing), where the browser has WebGL and
// computes the zones' lights in Oklab; the stage is then marked `data-halo-drawn` (the sheet hides the gradients' halo,
// which stays the source of the zones' lights, and shows the canvas). Elsewhere, the gradients' halo. Its pixels are
// drawn again only when the zones' lights, the person's light settings, the theme or the canvas's size (once settled)
// change; never per frame, never for the level, which stays the layer's opacity.

import { blueNoise, SEED } from "../../../model/screen/dither";
import { FRAGMENT, NOISE_SIDE, premultipliedOklab, VERTEX } from "./haloShader";

/** How long the canvas's size holds still before it is drawn at it, ms (the old pixels are stretched meanwhile). */
export const RESIZE_SETTLE_MS = 120;

/** The most pixels the canvas holds (2 M; a halo at 1440 × 900 is about 1 M): past it the halo is drawn smaller and
 *  shown pixelated (its dither a little coarser, never smoothed), so a large window allocates no more (an allocation at
 *  1920 × 1080, 2 x set off a 50 ms collection at 4 M). */
export const MOST_PIXELS = 2_097_152;

/** The zones in the conic gradient's order, clockwise from the top: the halo's variables for their lights. */
const ZONE_VARS = ["--t", "--r", "--b", "--l"] as const;

/** The canvas's backing size for a `w` × `h` device-pixel box (MOST_PIXELS at most). */
export function backingSize(w: number, h: number): [number, number] {
  const k = w * h > MOST_PIXELS ? Math.sqrt(MOST_PIXELS / (w * h)) : 1;
  return [Math.max(1, Math.round(w * k)), Math.max(1, Math.round(h * k))];
}

interface Gl {
  gl: WebGLRenderingContext;
  at: { size: WebGLUniformLocation | null; zones: (WebGLUniformLocation | null)[] };
}

/** Each canvas's program, kept while its context lives (a stage light switched off and on again reuses it). */
const made = new WeakMap<HTMLCanvasElement, Gl>();

/** The canvas's program, triangle and threshold tile; null where any of it fails. */
function setUp(canvas: HTMLCanvasElement): Gl | null {
  const kept = made.get(canvas);
  if (kept && !kept.gl.isContextLost()) return kept;
  const gl = canvas.getContext("webgl", {
    alpha: true,
    premultipliedAlpha: true,
    antialias: false,
    depth: false,
    stencil: false,
  });
  if (!gl) return null;
  const shader = (kind: number, text: string) => {
    const s = gl.createShader(kind);
    if (!s) return null;
    gl.shaderSource(s, text);
    gl.compileShader(s);
    return gl.getShaderParameter(s, gl.COMPILE_STATUS) ? s : null;
  };
  const vs = shader(gl.VERTEX_SHADER, VERTEX);
  const fs = shader(gl.FRAGMENT_SHADER, FRAGMENT);
  const program = gl.createProgram();
  if (!vs || !fs) return null;
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const p = gl.getAttribLocation(program, "p");
  gl.enableVertexAttribArray(p);
  gl.vertexAttribPointer(p, 2, gl.FLOAT, false, 0, 0);
  // the thresholds: a tile's blue-noise ranks (the stage dither's maker), a byte each
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  const ranks = Uint8Array.from(blueNoise(NOISE_SIDE, SEED));
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.LUMINANCE, NOISE_SIDE, NOISE_SIDE, 0, gl.LUMINANCE, gl.UNSIGNED_BYTE, ranks);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT);
  gl.uniform1i(gl.getUniformLocation(program, "uNoise"), 0);
  const g = {
    gl,
    at: {
      size: gl.getUniformLocation(program, "uSize"),
      zones: ["uTop", "uRight", "uBottom", "uLeft"].map((n) => gl.getUniformLocation(program, n)),
    },
  };
  made.set(canvas, g);
  return g;
}

/** The halo of `stage` drawn on `canvas`, its lights read from the gradients' halo `halo`. Returns its undoing; null
 *  where it cannot be drawn (the gradients' halo stays). */
export function drawHalo(stage: HTMLElement, canvas: HTMLCanvasElement, halo: HTMLElement): (() => void) | null {
  let g = setUp(canvas);
  if (!g) return null;
  // the zones' lights as computed: a probe in the halo, its colour each variable (mixed in Oklab, so computed in it)
  const probe = document.createElement("i");
  probe.hidden = true;
  halo.appendChild(probe);
  const lights = (): [number, number, number, number][] | null => {
    const out: [number, number, number, number][] = [];
    for (const v of ZONE_VARS) {
      probe.style.color = `var(${v})`;
      const c = premultipliedOklab(getComputedStyle(probe).color);
      if (!c) return null;
      out.push(c);
    }
    return out;
  };
  let shown = "";
  let frame = 0;
  const draw = () => {
    frame = 0;
    const z = lights();
    if (!g || !z) return;
    const key = `${String(canvas.width)}x${String(canvas.height)} ${z.flat().join(" ")}`;
    if (key === shown) return;
    shown = key;
    const { gl, at } = g;
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.uniform2f(at.size, canvas.width, canvas.height);
    z.forEach((c, i) => {
      gl.uniform4f(at.zones[i] ?? null, c[0], c[1], c[2], c[3]);
    });
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    stage.dataset.haloDrawn = "";
  };
  // what the lights are made of, read without a style recalculation: the painter's writes on the halo, the person's
  // light settings and recolouring (on the stage), the theme (the document's marks, the system's mode)
  const scheme = window.matchMedia("(prefers-color-scheme: dark)");
  const root = document.documentElement;
  let read = "";
  const sources = () =>
    [
      halo.getAttribute("style") ?? "",
      stage.style.getPropertyValue("--stage-light-strength"),
      stage.style.getPropertyValue("--stage-light-saturation"),
      stage.dataset.lightRecoloured ?? "",
      [...root.attributes].map((a) => `${a.name}=${a.value}`).join(" "),
      String(scheme.matches),
    ].join("|");
  const soon = () => {
    const now = sources();
    if (now === read && shown !== "") return;
    read = now;
    if (frame === 0) frame = requestAnimationFrame(draw);
  };
  // the canvas's size: its box in device pixels, once it has held still
  let settle: ReturnType<typeof setTimeout> | null = null;
  let box: [number, number] = [0, 0];
  const size = () => {
    settle = null;
    const [w, h] = backingSize(box[0], box[1]);
    // the same size: drawn already, unless the light was off (a kept canvas is drawn again)
    if (w === canvas.width && h === canvas.height && shown !== "") return;
    canvas.width = w;
    canvas.height = h;
    canvas.style.imageRendering = w < box[0] ? "pixelated" : "";
    shown = "";
    draw();
  };
  const ro = new ResizeObserver((entries) => {
    const e = entries[entries.length - 1];
    if (!e) return;
    // the page's own pixel ratio (`devicePixelContentBoxSize` reads the screen's under an emulated one)
    const dpr = window.devicePixelRatio;
    box = [Math.round(e.contentRect.width * dpr), Math.round(e.contentRect.height * dpr)];
    if (settle !== null) clearTimeout(settle);
    settle = setTimeout(size, shown === "" ? 0 : RESIZE_SETTLE_MS);
  });
  ro.observe(canvas);
  const mo = new MutationObserver(soon);
  mo.observe(halo, { attributes: true, attributeFilter: ["style"] });
  mo.observe(stage, { attributes: true });
  mo.observe(root, { attributes: true });
  scheme.addEventListener("change", soon);
  // a lost context: the gradients' halo until it is back
  const lost = (e: Event) => {
    e.preventDefault();
    g = null;
    made.delete(canvas);
    delete stage.dataset.haloDrawn;
  };
  const back = () => {
    g = setUp(canvas);
    shown = "";
    soon();
  };
  canvas.addEventListener("webglcontextlost", lost);
  canvas.addEventListener("webglcontextrestored", back);
  return () => {
    ro.disconnect();
    mo.disconnect();
    scheme.removeEventListener("change", soon);
    canvas.removeEventListener("webglcontextlost", lost);
    canvas.removeEventListener("webglcontextrestored", back);
    if (settle !== null) clearTimeout(settle);
    if (frame !== 0) cancelAnimationFrame(frame);
    probe.remove();
    delete stage.dataset.haloDrawn;
  };
}
