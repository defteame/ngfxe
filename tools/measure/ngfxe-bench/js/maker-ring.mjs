// SPDX-License-Identifier: MPL-2.0
// The maker's answers through shared memory: the same code as the web core's
// src/emulator/libs/app/ngfxe-core/src/maker-ring.ts, kept as JavaScript because the bench's pages open unbuilt and its
// runner runs in place. The core's test/maker-ring-copy.test.ts holds this file to it (types stripped), so a change is
// made in both. Where the page is cross-origin isolated (a `SharedArrayBuffer` can be made; Bun always), the second
// worker writes each answer into a ring both workers share and the core's worker reads it the next time its executor
// asks, within a slice, instead of after the slice when a message's turn comes. One writer (the maker), one reader
// (the core); a record is `[length: i32][id: u32][bytes, padded to 4]`, a length of -1 sends the reader back to the
// ring's start; the indices are byte offsets in the header's two words (the reader's, the writer's), published with
// `Atomics` after the bytes. A ring with no room for an answer leaves it to a message; the ring never fills up (the
// writer keeps a gap), so equal indices mean empty.

/** The header's bytes before the ring's. */
const HEAD = 16;

/** The longest answer that finds room in a ring of `sab`'s size once the ones before it are taken, wherever they lay. */
export const ringLongest = (sab) => (sab.byteLength - HEAD) / 2 - 8;

/** A ring of `bytes` bytes (a multiple of 4), its header beside, in shared memory. */
export function ringBuffer(bytes) {
  return new SharedArrayBuffer(HEAD + (bytes & ~3));
}

const pad = (n) => (n + 3) & ~3;

/** The maker's side: `write` puts an answer into the ring, or says there was no room. */
export function ringWriter(sab) {
  const idx = new Int32Array(sab, 0, 2);
  const cap = sab.byteLength - HEAD;
  const data = new Uint8Array(sab, HEAD, cap);
  const dv = new DataView(sab, HEAD, cap);
  return (id, out) => {
    const n = 8 + pad(out.length);
    let t = Atomics.load(idx, 1);
    const h = Atomics.load(idx, 0);
    if (t >= h) {
      const room = cap - t;
      if (!(room > n || (room === n && h !== 0))) {
        // back to the start, when the record fits before the reader
        if (h <= n) return false;
        dv.setInt32(t, -1, true);
        t = 0;
      }
    } else if (h - t <= n) {
      return false;
    }
    dv.setInt32(t, out.length, true);
    dv.setUint32(t + 4, id, true);
    data.set(out, t + 8);
    const next = t + n;
    Atomics.store(idx, 1, next === cap ? 0 : next);
    return true;
  };
}

/** Waits until the reader has taken an answer, or a few milliseconds: the reader wakes nobody. */
export function ringRoom(sab) {
  const idx = new Int32Array(sab, 0, 2);
  return () => {
    Atomics.wait(idx, 0, Atomics.load(idx, 0), 2);
  };
}

/** The core's side: `read` takes the next answer out of the ring (`[id, bytes]`), or `undefined` when it is empty. */
export function ringReader(sab) {
  const idx = new Int32Array(sab, 0, 2);
  const cap = sab.byteLength - HEAD;
  const data = new Uint8Array(sab, HEAD, cap);
  const dv = new DataView(sab, HEAD, cap);
  return () => {
    let h = Atomics.load(idx, 0);
    const t = Atomics.load(idx, 1);
    if (h === t) return undefined;
    let len = dv.getInt32(h, true);
    if (len === -1) {
      h = 0;
      Atomics.store(idx, 0, 0);
      if (t === 0) return undefined;
      len = dv.getInt32(0, true);
    }
    const id = dv.getUint32(h + 4, true);
    const out = data.slice(h + 8, h + 8 + len);
    const next = h + 8 + pad(len);
    Atomics.store(idx, 0, next === cap ? 0 : next);
    return [id, out];
  };
}
