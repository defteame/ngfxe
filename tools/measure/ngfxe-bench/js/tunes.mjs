// SPDX-License-Identifier: MPL-2.0
// The real-time suite's two MIDI files, written into DIR (tests/media holds them):
//
//   node tunes.mjs DIR
//
// - rt-heavy.mid: the tune the heavy load's Sound scene makes (tests/midlets/rt-load: Music.java's `tune()`), byte for
//   byte: a type 1 file, a tempo track and 16 channel tracks, running status, notes ended by velocity 0; 32 beats at 150
//   a minute; every melodic channel a four-note chord on each beat and a run of sixteenths over it, a bend and two
//   controllers a beat, drums on channel 10: more voices at once than a phone's synthesiser has;
// - rt-sp.mid: an SP-MIDI tune, type 0: the maximum instantaneous polyphony message first (channel 1 one voice, channel
//   2 two), then a scale on two channels, 16 beats at 120.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

const PPQ = 96;

/** A MIDI file's bytes as they are written: running status kept per track. */
class Bytes {
  constructor() {
    this.a = [];
    this.status = -1;
  }
  put(v) {
    this.a.push(v & 0xff);
  }
  ascii(s) {
    for (const c of s) this.put(c.charCodeAt(0));
  }
  u32(v) {
    this.put(v >>> 24);
    this.put(v >>> 16);
    this.put(v >>> 8);
    this.put(v);
  }
  u16(v) {
    this.put(v >>> 8);
    this.put(v);
  }
  vlq(v) {
    if (v >= 1 << 21) this.put(0x80 | (v >> 21));
    if (v >= 1 << 14) this.put(0x80 | ((v >> 14) & 0x7f));
    if (v >= 1 << 7) this.put(0x80 | ((v >> 7) & 0x7f));
    this.put(v & 0x7f);
  }
  /** A channel event after `delta` ticks, its status left out when the last one's is the same; `d2` -1: none. */
  event(delta, st, d1, d2) {
    this.vlq(delta);
    if (st !== this.status) {
      this.put(st);
      this.status = st;
    }
    this.put(d1);
    if (d2 >= 0) this.put(d2);
  }
  track() {
    this.ascii("MTrk");
    const at = this.a.length;
    this.u32(0);
    this.status = -1;
    return at;
  }
  end(at) {
    this.vlq(0);
    this.put(0xff);
    this.put(0x2f);
    this.put(0);
    const n = this.a.length - at - 4;
    this.a.splice(at, 4, (n >>> 24) & 0xff, (n >>> 16) & 0xff, (n >>> 8) & 0xff, n & 0xff);
    this.status = -1;
  }
  tempo(bpm) {
    const us = Math.floor(60000000 / bpm);
    this.vlq(0);
    this.put(0xff);
    this.put(0x51);
    this.put(3);
    this.put(us >> 16);
    this.put(us >> 8);
    this.put(us);
  }
}

function heavy() {
  const BEATS = 32;
  const b = new Bytes();
  b.ascii("MThd");
  b.u32(6);
  b.u16(1);
  b.u16(17);
  b.u16(PPQ);
  let at = b.track();
  b.tempo(150);
  b.end(at);
  for (let ch = 0; ch < 16; ch++) {
    at = b.track();
    let last = 0;
    if (ch === 9) {
      for (let s = 0; s < BEATS * 4; s++) {
        const t = (s * PPQ) / 4;
        const notes = s % 2 === 0 ? [36, 38, 42] : [42, 46];
        for (const n of notes) {
          b.event(t - last, 0x99, n, 110);
          last = t;
        }
        for (const n of notes) {
          b.event(t + 20 - last, 0x99, n, 0);
          last = t + 20;
        }
      }
    } else {
      const on = 0x90 | ch;
      b.event(0, 0xc0 | ch, (ch * 8 + 1) % 128, -1);
      b.event(0, 0xb0 | ch, 7, 100);
      const root = 36 + ((ch * 5) % 36);
      for (let beat = 0; beat < BEATS; beat++) {
        const t = beat * PPQ;
        const base = root + (beat % 4) * 2;
        const chord = [base, base + 4, base + 7, base + 11];
        for (const n of chord) {
          b.event(t - last, on, n, 90);
          last = t;
        }
        for (let s = 0; s < 4; s++) {
          const ts = t + (s * PPQ) / 4;
          const note = root + 12 + (((beat * 4 + s) * 7) % 24);
          if (s === 2) {
            const bend = 0x2000 + ((beat % 8) - 4) * 0x200;
            b.event(ts - last, 0xe0 | ch, bend & 0x7f, bend >> 7);
            b.event(0, 0xb0 | ch, 10, (beat * 16 + ch * 8) % 128);
            b.event(0, 0xb0 | ch, 1, (beat * 9) % 128);
            last = ts;
          }
          b.event(ts - last, on, note, 80);
          last = ts;
          if (s === 3) {
            b.event(t + PPQ - 6 - last, on, chord[0], 0);
            for (const n of chord.slice(1)) b.event(0, on, n, 0);
            last = t + PPQ - 6;
          }
          const off = ts + PPQ / 4 - 3;
          b.event(off - last, on, note, 0);
          last = off;
        }
      }
    }
    b.end(at);
  }
  return Buffer.from(b.a);
}

function sp() {
  const b = new Bytes();
  b.ascii("MThd");
  b.u32(6);
  b.u16(0);
  b.u16(1);
  b.u16(PPQ);
  const at = b.track();
  b.vlq(0);
  for (const v of [0xf0, 0x08, 0x7f, 0x7f, 0x0b, 0x01, 0x00, 0x01, 0x01, 0x02, 0xf7]) b.put(v);
  b.tempo(120);
  b.status = -1;
  const scale = [0, 2, 4, 5, 7, 9, 11, 12];
  b.event(0, 0xc0, 0, -1);
  b.event(0, 0xc1, 40, -1);
  let last = 0;
  for (let beat = 0; beat < 16; beat++) {
    const t = beat * PPQ;
    const n0 = 60 + scale[beat % 8];
    const n1 = 48 + scale[(beat + 4) % 8];
    b.event(t - last, 0x90, n0, 100);
    b.event(0, 0x91, n1, 90);
    b.event(PPQ - 8, 0x90, n0, 0);
    b.event(0, 0x91, n1, 0);
    last = t + PPQ - 8;
  }
  b.end(at);
  return Buffer.from(b.a);
}

const dir = process.argv[2];
if (!dir) {
  console.error("usage: node tunes.mjs DIR");
  process.exit(2);
}
for (const [name, bytes] of [
  ["rt-heavy.mid", heavy()],
  ["rt-sp.mid", sp()],
]) {
  writeFileSync(join(dir, name), bytes);
  console.log(`${name} ${bytes.length} bytes`);
}
