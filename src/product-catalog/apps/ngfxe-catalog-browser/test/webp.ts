// SPDX-License-Identifier: MPL-2.0
// A lossless WebP encoder for the tests' drawn pictures, with no dependency. It writes the simplest VP8L bitstream
// (RFC 9649), not a small one: no transform, no colour cache, no backward reference, and one prefix-code group with
// 8-bit codes for green, red and blue and a one-symbol (zero-bit) code for alpha. That is three bytes a pixel.

/** A bit writer, least significant bit first, as VP8L reads them. */
class Bits {
  private readonly bytes: number[] = [];
  private acc = 0;
  private n = 0;

  /** Writes the low `count` bits of `value`, lowest first. */
  put(value: number, count: number): void {
    for (let i = 0; i < count; i++) {
      this.acc |= ((value >>> i) & 1) << this.n;
      if (++this.n === 8) {
        this.bytes.push(this.acc);
        this.acc = 0;
        this.n = 0;
      }
    }
  }

  /** Writes a `length`-bit prefix code, highest bit first (as canonical codes are read). */
  code(code: number, length: number): void {
    for (let i = length - 1; i >= 0; i--) this.put((code >>> i) & 1, 1);
  }

  done(): Uint8Array {
    if (this.n > 0) this.bytes.push(this.acc);
    return Uint8Array.from(this.bytes);
  }
}

/** The order the code-length code's lengths are written in (RFC 9649 §3.7.2.1.2). */
const CODE_LENGTH_ORDER = [17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

/** Writes a normal prefix code that gives the first 256 symbols of `alphabet` 8 bits and the rest none. Its
 *  code-length code gives the lengths 0 and 8 one bit each (`0` and `1`). */
function eightBitCode(w: Bits, alphabet: number): void {
  w.put(0, 1); // a normal code
  const last = CODE_LENGTH_ORDER.indexOf(8);
  w.put(last + 1 - 4, 4);
  for (const symbol of CODE_LENGTH_ORDER.slice(0, last + 1)) w.put(symbol === 0 || symbol === 8 ? 1 : 0, 3);
  w.put(0, 1); // every symbol's length follows
  for (let s = 0; s < alphabet; s++) w.code(s < 256 ? 1 : 0, 1);
}

/** Writes a simple prefix code of one 8-bit symbol, which takes no bits to read. */
function oneSymbol(w: Bits, symbol: number): void {
  w.put(1, 1); // simple
  w.put(0, 1); // one symbol
  w.put(1, 1); // of eight bits
  w.put(symbol, 8);
}

/** Encodes an opaque picture as a lossless WebP: `rgba` holds its `width` × `height` pixels, four bytes each. */
export function webp(rgba: Uint8Array, width: number, height: number): Uint8Array {
  if (width < 1 || height < 1 || width > 16384 || height > 16384 || rgba.length !== width * height * 4)
    throw new Error(`not a picture of ${width} × ${height}`);
  const w = new Bits();
  w.put(0x2f, 8); // the signature
  w.put(width - 1, 14);
  w.put(height - 1, 14);
  w.put(0, 1); // no alpha used
  w.put(0, 3); // version 0
  w.put(0, 1); // no transform
  w.put(0, 1); // no colour cache
  w.put(0, 1); // one prefix-code group
  eightBitCode(w, 256 + 24); // green, and backward-reference lengths (none used)
  eightBitCode(w, 256); // red
  eightBitCode(w, 256); // blue
  oneSymbol(w, 255); // alpha: opaque
  w.put(1, 1); // the distance code: simple, one symbol of one bit, 0
  w.put(0, 1);
  w.put(0, 1);
  w.put(0, 1);
  for (let i = 0; i < rgba.length; i += 4) {
    if (rgba[i + 3] !== 255) throw new Error("an opaque picture only");
    w.code(rgba[i + 1] ?? 0, 8);
    w.code(rgba[i] ?? 0, 8);
    w.code(rgba[i + 2] ?? 0, 8);
  }
  const stream = w.done();
  const chunk = stream.length + (stream.length & 1);
  const out = new Uint8Array(12 + 8 + chunk);
  const view = new DataView(out.buffer);
  out.set([0x52, 0x49, 0x46, 0x46], 0); // RIFF
  view.setUint32(4, 4 + 8 + chunk, true);
  out.set([0x57, 0x45, 0x42, 0x50], 8); // WEBP
  out.set([0x56, 0x50, 0x38, 0x4c], 12); // VP8L
  view.setUint32(16, stream.length, true);
  out.set(stream, 20);
  return out;
}
