// SPDX-License-Identifier: MPL-2.0
// The vibra's buzz measured on its offline render (`window.__ngfxe.buzz`: `src/core/buzz.ts`'s `renderBuzz`, a 16-bit
// mono PCM WAV): its level while running, its pitch as the motor spins up and coasts down, its strongest spectral
// peaks, and the largest sample step at its edges beside the largest anywhere; and the figures it is held to (`HAND`,
// `holdsHand`) for `./haptics.mjs`'s row.

/** The samples of a WAV of 16-bit mono PCM (its data after a 44-byte header), as numbers in [-1, 1]. */
export function wavSamples(bytes) {
  const n = (bytes.length - 44) >> 1;
  const x = new Float64Array(n);
  for (let i = 0; i < n; i++) x[i] = bytes.readInt16LE(44 + i * 2) / 32768;
  return x;
}

const rmsOf = (x, a = 0, b = x.length) => {
  let s = 0;
  for (let i = a; i < b; i++) s += x[i] * x[i];
  return Math.sqrt(s / Math.max(1, b - a));
};

/** A 2-pole low-pass (RBJ's), run forward. */
function lowpass(x, hz, rate, q = Math.SQRT1_2) {
  const w = (2 * Math.PI * hz) / rate;
  const al = Math.sin(w) / (2 * q);
  const cw = Math.cos(w);
  const a0 = 1 + al;
  const [b0, b1, b2, a1, a2] = [(1 - cw) / 2 / a0, (1 - cw) / a0, (1 - cw) / 2 / a0, (-2 * cw) / a0, (1 - al) / a0];
  const y = new Float64Array(x.length);
  let [x1, x2, y1, y2] = [0, 0, 0, 0];
  for (let i = 0; i < x.length; i++) {
    const v = b0 * x[i] + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
    [x2, x1, y2, y1] = [x1, x[i], y1, v];
    y[i] = v;
  }
  return y;
}

/** The fundamental at `t` seconds over a ±15 ms window of `lp` (the low-passed render): the period by the strongest
 *  normalised autocorrelation over 30 to 300 Hz, taking its first local maximum within 90 % of the strongest, never a
 *  multiple; null where nearly silent. */
function fundamentalAt(lp, t, rate, half = 0.015) {
  const c = Math.round(t * rate);
  const a = Math.max(0, c - Math.round(half * rate));
  const b = Math.min(lp.length, c + Math.round(half * rate));
  if (rmsOf(lp, a, b) < 1e-5) return null;
  const lo = Math.round(rate / 300);
  const hi = Math.min(Math.round(rate / 30), Math.round((b - a) * 0.6));
  const r = new Float64Array(hi + 1);
  let max = 0;
  for (let lag = lo; lag <= hi; lag++) {
    let [s, e1, e2] = [0, 0, 0];
    for (let i = a; i + lag < b; i++) {
      s += lp[i] * lp[i + lag];
      e1 += lp[i] * lp[i];
      e2 += lp[i + lag] * lp[i + lag];
    }
    r[lag] = s / Math.sqrt(e1 * e2 || 1);
    max = Math.max(max, r[lag]);
  }
  for (let lag = lo + 1; lag < hi; lag++) {
    if (r[lag] >= 0.9 * max && r[lag] >= r[lag - 1] && r[lag] >= r[lag + 1]) return Math.round((rate / lag) * 10) / 10;
  }
  return null;
}

/** An in-place radix-2 FFT. */
function fft(re, im) {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) {
    let bit = n >> 1;
    for (; j & bit; bit >>= 1) j ^= bit;
    j ^= bit;
    if (i < j) {
      [re[i], re[j]] = [re[j], re[i]];
      [im[i], im[j]] = [im[j], im[i]];
    }
  }
  for (let len = 2; len <= n; len <<= 1) {
    const ang = (-2 * Math.PI) / len;
    for (let i = 0; i < n; i += len)
      for (let k = 0; k < len / 2; k++) {
        const [wr, wi] = [Math.cos(ang * k), Math.sin(ang * k)];
        const [ar, ai] = [re[i + k + len / 2], im[i + k + len / 2]];
        const [tr, ti] = [ar * wr - ai * wi, ar * wi + ai * wr];
        re[i + k + len / 2] = re[i + k] - tr;
        im[i + k + len / 2] = im[i + k] - ti;
        re[i + k] += tr;
        im[i + k] += ti;
      }
  }
}

/** The spectrum's three strongest peaks over 16,384 samples of a run's steady part (from 0.2 s after `on`, Hann
 *  window), each at least 40 Hz from a stronger one: hertz, and dB under the strongest. */
function topPeaks(x, on, rate) {
  const n = 16384;
  const a = Math.round((on + 0.2) * rate);
  const re = new Float64Array(n);
  const im = new Float64Array(n);
  for (let i = 0; i < n; i++) re[i] = (x[a + i] ?? 0) * (0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (n - 1)));
  fft(re, im);
  const mag = Float64Array.from({ length: n / 2 }, (_, i) => Math.hypot(re[i], im[i]));
  const hz = (i) => (i * rate) / n;
  const maxima = [];
  for (let i = 2; i < n / 2 - 2; i++) {
    if (hz(i) < 30) continue;
    if (mag[i] > mag[i - 1] && mag[i] >= mag[i + 1] && mag[i] > mag[i - 2] && mag[i] >= mag[i + 2]) maxima.push(i);
  }
  maxima.sort((p, q) => mag[q] - mag[p]);
  const kept = [];
  for (const i of maxima) {
    if (kept.every((k) => Math.abs(hz(k) - hz(i)) >= 40)) kept.push(i);
    if (kept.length === 3) break;
  }
  const top = mag[kept[0]] || 1;
  return kept.map((i) => ({ hz: Math.round(hz(i)), bin: i, db: Math.round(20 * Math.log10(mag[i] / top) * 10) / 10 }));
}

/** The FFT's bin width of the peaks' spectrum, hertz. */
export const BIN_HZ = 48_000 / 16384;

/** The render's figures, the vibra switched at `edges` (seconds, on and off alternately from the first): the first
 *  run's level (RMS, dBFS) and peak; the fundamental 20, 60 and 200 ms after the first on and 30 ms after the first
 *  off; the top three spectral peaks; the largest sample step within ±2 ms of any edge, and anywhere. */
export function buzzFigures(x, edges, rate = 48_000) {
  const [on, off] = edges;
  const lp = lowpass(lowpass(x, 300, rate), 300, rate);
  const rms = rmsOf(x, Math.round(on * rate), Math.round(off * rate));
  let [edge, all] = [0, 0];
  for (let i = 1; i < x.length; i++) all = Math.max(all, Math.abs(x[i] - x[i - 1]));
  for (const t of edges) {
    const c = Math.round(t * rate);
    const w = Math.round(0.002 * rate);
    for (let i = Math.max(1, c - w); i < Math.min(x.length, c + w); i++)
      edge = Math.max(edge, Math.abs(x[i] - x[i - 1]));
  }
  return {
    rms: Math.round(rms * 10000) / 10000,
    rms_dbfs: Math.round(20 * Math.log10(rms || 1e-12) * 10) / 10,
    peak: Math.round(x.reduce((m, v) => Math.max(m, Math.abs(v)), 0) * 10000) / 10000,
    f_on_20ms: fundamentalAt(lp, on + 0.02, rate),
    f_on_60ms: fundamentalAt(lp, on + 0.06, rate),
    f_on_200ms: fundamentalAt(lp, on + 0.2, rate),
    f_off_30ms: fundamentalAt(lp, off + 0.03, rate),
    peaks: topPeaks(x, on, rate),
    edge_step: Math.round(edge * 10000) / 10000,
    max_step: Math.round(all * 10000) / 10000,
  };
}

/** The buzz's reference figures (a small motor heard in a hand), measured on its first render (three 0.6 s runs, 0.4 s
 *  apart, from 0.1 s): the first run's level, its pitch 20, 60 and 200 ms after start and 30 ms after stop, and the
 *  three strongest peaks. The render is seeded and the same each time. */
export const HAND = {
  rms: 0.0176,
  pitch: { f_on_20ms: 90.4, f_on_60ms: 134.8, f_on_200ms: 159.5, f_off_30ms: 91.6 },
  peaksHz: [158, 319, 478],
};

/** Whether figures `f` (`buzzFigures`'s, same pattern) hold to `HAND`: each pitch within 5 %, each peak within one bin
 *  of one of `f`'s three, the level within 0.5 dB, no edge step larger than the running sound's, the peak at most 0.15;
 *  with what misses. */
export function holdsHand(f) {
  const misses = [];
  for (const [k, want] of Object.entries(HAND.pitch)) {
    const got = f[k];
    if (got === null || Math.abs(got - want) > want * 0.05) misses.push(`${k} ${String(got)} Hz, not ${want} ± 5 %`);
  }
  for (const want of HAND.peaksHz) {
    const bin = Math.round(want / BIN_HZ);
    if (!f.peaks.some((p) => Math.abs(p.bin - bin) <= 1)) misses.push(`no peak within a bin of ${want} Hz`);
  }
  const db = 20 * Math.log10(f.rms / HAND.rms);
  if (Math.abs(db) > 0.5) misses.push(`RMS ${f.rms}, ${db.toFixed(2)} dB from ${HAND.rms}`);
  if (f.edge_step > f.max_step) misses.push(`a step of ${f.edge_step} at an edge, past the running ${f.max_step}`);
  if (f.peak > 0.15) misses.push(`peak ${f.peak}`);
  return { ok: misses.length === 0, misses };
}
