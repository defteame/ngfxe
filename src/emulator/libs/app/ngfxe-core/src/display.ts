// SPDX-License-Identifier: MPL-2.0
// The display's two rules a page shares with the core: how the screen dims as its backlight fades, and the size at
// which a canvas shows pixel-exactly. The mock's test pattern (./mock/screen.ts) and a page that veils an undimmed
// screen use the first; a page that sizes the canvas uses the second.

/** The screen's brightness, percent (`status::dim_factor`): 40 unlit to 100 at full light; a phone off is unlit. */
export function dimFactor(powered: boolean, displayLight: number): number {
  const light = powered ? Math.min(100, Math.max(0, Math.trunc(displayLight))) : 0;
  return 40 + Math.trunc((60 * light) / 100);
}

/** The CSS size that shows a canvas of `width × height` pixels pixel-exactly in `avail` CSS pixels at `dpr` device
 *  pixels per CSS pixel: an integer number of device pixels per canvas pixel, as large as fits (at least 1). */
export function exactSize(
  width: number,
  height: number,
  avail: { width: number; height: number },
  dpr: number,
): { cssWidth: number; cssHeight: number; factor: number } {
  const dev = { width: avail.width * dpr, height: avail.height * dpr };
  const factor = Math.max(1, Math.floor(Math.min(dev.width / width, dev.height / height)));
  return { cssWidth: (width * factor) / dpr, cssHeight: (height * factor) / dpr, factor };
}
