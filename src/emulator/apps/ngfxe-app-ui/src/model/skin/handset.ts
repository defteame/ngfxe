// SPDX-License-Identifier: MPL-2.0
// The handset printed on the drawn phone's call keys (`../../features/phone/face/DrawnPhone.tsx`), the project's own
// drawing: a classic receiver — its handle arched, its ear and mouth pieces flared, their corners rounded — one filled
// shape. End's lies in its cradle, the pieces down (the "hung up" sign); Send's is the same receiver lifted, turned
// 45° clockwise (the pieces toward the lower left, as a person holds it). Placed on whole pixels: the receiver as wide
// as a whole number of pixels, and End's — level — with its pieces' flat feet and its sides on pixel edges, so it stays
// crisp at every scale the phone is drawn at; Send's turned one has its middle on a pixel.

/** The receiver, level, in a 24-unit box: [`LEFT`, `RIGHT`] wide, [`TOP`, `BOTTOM`] high, the pieces' feet straight
 *  along `BOTTOM`. */
export const HANDSET =
  "M2.6 16.6Q1.2 16.6 1.3 15.2L1.8 12C2.4 8.6 6.6 6.6 12 6.6C17.4 6.6 21.6 8.6 22.2 12L22.7 15.2Q22.8 16.6 21.4 " +
  "16.6L17.2 16.6Q15.9 16.6 16 15.3L16.2 13.6C15.6 11.6 14 10.9 12 10.9C10 10.9 8.4 11.6 7.8 13.6L8 15.3Q8.1 16.6 " +
  "6.8 16.6Z";
export const LEFT = 1.2;
export const RIGHT = 22.8;
export const TOP = 6.6;
export const BOTTOM = 16.6;
/** The receiver's width on a key, in the drawn phone's unit (a hundredth of its body's width). */
export const WIDTH_U = 8.2;

/** Where the receiver is drawn on a call key: its transform (design units to the phone's pixels), the scale, and the
 *  box it covers when level (End's; the phone's pixels). */
interface HandsetPlace {
  transform: string;
  scale: number;
  box: { left: number; right: number; top: number; bottom: number };
}

/** A number for an attribute: four decimals at most (a scale's error stays well under a pixel's hundredth). */
const n = (v: number) => Math.round(v * 10_000) / 10_000;

/** The receiver on Send (`lifted`) or End, its middle at `(x, y)`, the phone's unit `u`: module head. */
export function handsetPlace(lifted: boolean, x: number, y: number, u: number): HandsetPlace {
  const width = Math.max(8, Math.round(WIDTH_U * u));
  const scale = width / (RIGHT - LEFT);
  const h = (BOTTOM - TOP) * scale;
  if (lifted) {
    const cx = Math.round(x);
    const cy = Math.round(y);
    const mx = (LEFT + RIGHT) / 2;
    const my = (TOP + BOTTOM) / 2;
    return {
      transform: `translate(${cx} ${cy}) rotate(45) scale(${n(scale)}) translate(${n(-mx)} ${n(-my)})`,
      scale,
      box: { left: cx - width / 2, right: cx + width / 2, top: cy - h / 2, bottom: cy + h / 2 },
    };
  }
  const left = Math.round(x - width / 2);
  const bottom = Math.round(y + h / 2);
  return {
    transform: `translate(${n(left - LEFT * scale)} ${n(bottom - BOTTOM * scale)}) scale(${n(scale)})`,
    scale,
    box: { left, right: left + width, top: bottom - h, bottom },
  };
}
