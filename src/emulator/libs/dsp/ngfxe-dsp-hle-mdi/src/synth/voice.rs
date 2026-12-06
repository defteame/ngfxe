// SPDX-License-Identifier: MPL-2.0

//! A voice: its record (the DSP's `0x288` words, laid out as the DSP lays them), its start from an instrument
//! (`0x045889`), its per-slice work (`0x044F3C`: the modulation curves, the LFOs, the envelope, the pitch, the filter
//! and the render into the mix) and its end. Every quantity is the DSP's, to the bit \[C\].

use super::fixed::{dbl, fixmul, mul32, rate_factor, s16, set_dbl, step_of, udbl};
use super::tables::{DECAY, FILTER_KEY, LOG_TIME, VELOCITY, fine, pitch};
use super::{SLICE, SLICE_US, Synth};
use crate::bank::Bank;
use crate::synth::song as so;

/// Words of a voice record.
pub(crate) const VW: usize = 0x288;

// The voice record's words [C].
/// 0 free, 1 being started, 3 released, 4 playing.
pub(crate) const MODE: usize = 0x00;
/// The release's slices left when the envelope has a single release stage.
pub(crate) const DECAY_LEFT: usize = 0x01;
/// The start stamp, u32: `10000 · (slice + 1) + serial`.
pub(crate) const STAMP: usize = 0x02;
/// The instrument's bank word address.
pub(crate) const INST: usize = 0x04;
/// The song the voice plays (the model's tag: nonzero).
pub(crate) const SONG: usize = 0x05;
/// The sample's first word, u32 (`0x200000 +` its bank word).
pub(crate) const SAMPLE: usize = 0x08;
/// One past its last word, u32.
pub(crate) const SAMPLE_END: usize = 0x0A;
/// The loop's first word, u32 (0: no loop).
pub(crate) const LOOP_START: usize = 0x0C;
/// One past the loop's last word, u32 (0: no loop).
pub(crate) const LOOP_END: usize = 0x0E;
/// The position in the sample, 20.12.
pub(crate) const PHASE: usize = 0x10;
/// The pitch, 16.16.
pub(crate) const PITCH_W: usize = 0x12;
/// The sample rate's factor, 16.16.
pub(crate) const RATE: usize = 0x14;
/// Sample words a slice advances, rounded up (0: to recompute).
pub(crate) const SPAN: usize = 0x16;
/// The key.
pub(crate) const KEY: usize = 0x17;
/// The song's transpose at the start.
pub(crate) const TRANSPOSE: usize = 0x18;
/// The key the pitch table is read at.
pub(crate) const PLAY_KEY: usize = 0x19;
/// The instrument id.
pub(crate) const IID: usize = 0x1A;
/// The channel.
pub(crate) const CH: usize = 0x1B;
/// The track.
pub(crate) const TRACK: usize = 0x1C;
/// The note's volume, u32.
pub(crate) const NOTE_VOL: usize = 0x1E;
/// This slice's level (the envelope's times the sustain's, scaled by the volume LFO).
pub(crate) const LEVEL: usize = 0x20;
/// This slice's level before the LFO — what a steal compares.
pub(crate) const ENV: usize = 0x21;
/// The velocity's volume.
pub(crate) const VEL: usize = 0x22;
/// The channel's bend, 1/256 semitone.
pub(crate) const BEND: usize = 0x23;
/// The channel's modulation wheel.
pub(crate) const MODW: usize = 0x24;
/// The modulation wheel the curves last saw.
pub(crate) const MODW_SEEN: usize = 0x25;
/// The bend the pitch was last computed at.
pub(crate) const BEND_SEEN: usize = 0x26;
/// Bits 12–15: the pedal (1 held down at the start, 2 released while held); bits 8–11: the filter's kind.
pub(crate) const PEDAL: usize = 0x28;
/// Bit 14: sample and hold (the instrument's flag `0x200`).
pub(crate) const FLAGS2: usize = 0x29;
/// The main envelope's record (`0x32` words, from the instrument's `0x19E`).
pub(crate) const ADSR: usize = 0x30;
/// The volume LFO's product, 20.12 (0x1000 = 1).
pub(crate) const VOL_LFO: usize = 0x62;
/// The LFOs.
pub(crate) const LFO_COUNT: usize = 0x64;
/// The first LFO's record (`0x42` words each).
pub(crate) const LFO0: usize = 0x66;
/// An LFO record's length.
pub(crate) const LFO_W: usize = 0x42;
/// The render's amplitude, u32.
pub(crate) const AMP: usize = 0x1F2;
/// The resonant filter's delay line (128 words).
pub(crate) const DELAY: usize = 0x1F6;
/// The filter's state (its high word).
pub(crate) const FILT_Z: usize = 0x278;
/// The filter's first frequency.
pub(crate) const FILT_F0: usize = 0x27A;
/// The filter's amount this slice.
pub(crate) const FILT_AMT: usize = 0x27C;
/// The filter's frequency this slice.
pub(crate) const FILT_FREQ: usize = 0x27E;
/// The filter's resonance this slice.
pub(crate) const FILT_RES: usize = 0x280;
/// The instrument's filter amount.
pub(crate) const INST_AMT: usize = 0x282;
/// The instrument's filter frequency (≤ 0: tracks the key).
pub(crate) const INST_FREQ: usize = 0x284;
/// The instrument's resonance.
pub(crate) const INST_RES: usize = 0x286;

// The envelope record, relative to its start (ADSR or an LFO's own at +0x10).
/// The time in the stage, µs.
const E_TIME: usize = 0x00;
/// The level now.
pub(crate) const E_LEVEL: usize = 0x02;
/// The level at the stage's start.
const E_FROM: usize = 0x04;
/// The sustain's decay factor, 16.16.
pub(crate) const E_SUSTAIN: usize = 0x06;
/// The stages' levels (8 dbl).
pub(crate) const E_LEVELS: usize = 0x08;
/// The stages' times (8 dbl).
pub(crate) const E_TIMES: usize = 0x18;
/// The stages' kinds (8 words): 2 sustain, 3 last, 6 release.
pub(crate) const E_KINDS: usize = 0x28;
/// The mode: 2 sustaining, 3 done, 6 releasing.
pub(crate) const E_MODE: usize = 0x30;
/// The stage.
pub(crate) const E_STAGE: usize = 0x31;

// An LFO record, relative to its start.
/// The level's offset, 16.16.
const L_OFFSET: usize = 0x00;
/// The LFO's depth, 16.16.
pub(crate) const L_DEPTH: usize = 0x02;
/// The period, µs.
pub(crate) const L_PERIOD: usize = 0x04;
/// The time in the period, µs.
const L_TIME: usize = 0x08;
/// The phase, 0..0xFFFF.
const L_PHASE: usize = 0x0A;
/// The destination: 0x0A filter amount, 0x0B volume, 0x0C pitch, 0x0F filter frequency, 0x10 resonance.
pub(crate) const L_DEST: usize = 0x0C;
/// The waveform.
const L_SHAPE: usize = 0x0D;
/// The LFO's own envelope.
const L_ENV: usize = 0x10;

/// The instrument record's words the start reads.
pub(crate) const REC_W: usize = 0x218;

/// A voice record.
pub(crate) type Voice = [u16; VW];

/// Whether the envelope sustains: a voice playing, or held by the pedal from its start (0x044FA1).
fn sustaining(w: &Voice) -> bool {
    w[MODE] == 4 || (w[PEDAL] >> 12) & 0xF == 1
}

/// The LFO's waveform at `ph` (0x044B8B), 16.16.
fn lfo_wave(shape: u16, ph: i32) -> i32 {
    match shape {
        0x19 => (1i32 << 16).wrapping_sub(ph.wrapping_shl(1)),
        0x1A => ph.wrapping_sub(0x8000).wrapping_shl(1),
        0x18 => {
            if 0x8000 >= ph {
                1 << 16
            } else {
                0
            }
        }
        0x17 => {
            if 0x8000 >= ph {
                1 << 16
            } else {
                -(1 << 16)
            }
        }
        _ => {
            if 0x8000 >= ph {
                ph.wrapping_sub(0x4000).wrapping_shl(2)
            } else {
                (3i32 << 16).wrapping_sub(ph.wrapping_shl(2))
            }
        }
    }
}

impl Synth {
    /// A sustain's decay factor for a stage level below 0 (0x044A97): `-level/50000` indexes the decay table when the
    /// level is a time (below −50 µs·…), else the level indexes miniBAE's time table first.
    #[cold]
    fn decay_factor(&mut self, level: i32) -> u32 {
        let idx = if level < -50 {
            self.sdiv(level, 50_000).wrapping_neg()
        } else {
            let t = LOG_TIME.get(level.unsigned_abs() as usize).copied().unwrap_or(0);
            self.udiv(t, 50_000).cast_signed()
        };
        // [D] an index past the table reads the DSP's memory after it: the model reads the table's last
        u32::from(
            DECAY
                .get(idx.max(0) as usize)
                .copied()
                .unwrap_or(DECAY[DECAY.len() - 1]),
        )
    }

    /// One envelope's slice (0x04499F) over the record at word `r` of voice `vi`.
    #[cold]
    fn envelope(&mut self, vi: usize, r: usize, sustain: bool) {
        let vi = vi & 0xF;
        let mut w = self.v[vi];
        let mut time = dbl(&w, r + E_TIME);
        let mut stage = usize::from(w[r + E_STAGE] & 7);
        if !sustain && w[r + E_MODE] != 6 && w[r + E_MODE] != 3 {
            for i in 0..super::opaque(8) {
                let i = i & 7;
                let k = w[r + E_KINDS + i];
                if k == 6 || k == 3 {
                    stage = i;
                    let l = udbl(&w, r + E_LEVEL);
                    set_dbl(&mut w, r + E_FROM, l);
                    break;
                }
                if k == 2 {
                    stage = i + 1;
                    let l = udbl(&w, r + E_LEVEL);
                    set_dbl(&mut w, r + E_FROM, l);
                    break;
                }
            }
            w[r + E_MODE] = 6;
            time = 0;
        }
        let st = stage & 7;
        let kind = w[r + E_KINDS + st];
        let level = dbl(&w, r + E_LEVELS + 2 * st);
        let t_stage = dbl(&w, r + E_TIMES + 2 * st);
        if kind == 2 {
            w[r + E_MODE] = 2;
            if level < 0 {
                let sdl = udbl(&w, r + E_SUSTAIN);
                if sdl != 0 {
                    self.v[vi] = w;
                    let f = self.decay_factor(level);
                    w = self.v[vi];
                    set_dbl(&mut w, r + E_SUSTAIN, fixmul(sdl, f));
                }
            } else if time != 0 {
                time = time.wrapping_add(SLICE_US);
                if time >= t_stage {
                    time = t_stage;
                }
                let d = t_stage >> 6;
                let t = if d != 0 { self.sdiv(time.wrapping_shl(6), d) } else { 0 };
                let from = dbl(&w, r + E_FROM);
                let v = from.wrapping_add(mul32(level.wrapping_sub(from), t) >> 12);
                set_dbl(&mut w, r + E_LEVEL, v.cast_unsigned());
            }
        } else {
            time = time.wrapping_add(SLICE_US);
            if time >= t_stage {
                set_dbl(&mut w, r + E_FROM, level.cast_unsigned());
                set_dbl(&mut w, r + E_LEVEL, level.cast_unsigned());
                time = time.wrapping_sub(t_stage);
                if kind == 3 {
                    w[r + E_MODE] = 3;
                    time = time.wrapping_sub(SLICE_US);
                } else {
                    stage += 1;
                }
            } else if time != 0 {
                let t = self.sdiv(time.wrapping_shl(6), t_stage >> 6);
                let from = dbl(&w, r + E_FROM);
                let v = from.wrapping_add(mul32(level.wrapping_sub(from), t) >> 12);
                set_dbl(&mut w, r + E_LEVEL, v.cast_unsigned());
            }
        }
        set_dbl(&mut w, r + E_TIME, time.cast_unsigned());
        w[r + E_STAGE] = (stage & 7) as u16;
        self.v[vi] = w;
    }

    /// A curve's scalar for `val` (12 words: its points' values from 0, their positions from 4, the count at 10): the
    /// last segment that holds `val`, interpolated with the C runtime's division; `val` itself when none does.
    fn curve(&mut self, cv: &[u16], val: u32) -> u32 {
        let mut scalar = val;
        for p in 0..usize::from(cv.get(10).copied().unwrap_or(0)) {
            let (x, x2) = (
                u32::from(cv.get(4 + p).copied().unwrap_or(0)),
                u32::from(cv.get(5 + p).copied().unwrap_or(0)),
            );
            if val < x || x2 < val {
                continue;
            }
            let y = cv.get(p).copied().unwrap_or(0);
            scalar = u32::from(y);
            if x != x2 {
                let q = self.udiv(val.wrapping_sub(x) << 8, x2.wrapping_sub(x));
                let dy = s16(cv.get(p + 1).copied().unwrap_or(0)).wrapping_sub(i32::from(y));
                scalar = u32::from(y).wrapping_add(mul32(q.cast_signed(), dy).cast_unsigned() >> 8);
            }
        }
        scalar
    }

    /// The modulation wheel's curves when it moved (0x044C19): the instrument's curves tied to the wheel (`0x32`)
    /// rescale the filter, the LFOs' levels and periods from the instrument's own values.
    #[cold]
    fn wheel_curves<B: Bank + ?Sized>(&mut self, bank: &B, vi: usize) {
        let vi = vi & 0xF;
        let w = &mut self.v[vi];
        if w[MODW_SEEN] == w[MODW] {
            return;
        }
        w[MODW_SEEN] = w[MODW];
        let inst = u32::from(w[INST]);
        if inst == 0 {
            return;
        }
        let n = bank.word(inst + 9);
        if n == 0 {
            return;
        }
        for c in 0..u32::from(n) {
            let mut cv = [0u16; 12];
            bank.words(inst + 0x1D0 + 12 * c, &mut cv);
            if cv[8] != 0x32 {
                continue;
            }
            let val = u32::from(self.v[vi][MODW]);
            let scalar = self.curve(&cv[..], val);
            let sc = scalar.cast_signed();
            let scale = |v: i32| mul32(v, sc).cast_unsigned() >> 8;
            let lfos = s16(self.v[vi][LFO_COUNT]);
            match cv[9] {
                0x0F => {
                    let base = bank.dword(inst + 0x0C);
                    set_dbl(&mut self.v[vi], INST_FREQ, scale(base));
                }
                0x0A => {
                    let base = bank.dword(inst + 0x10);
                    set_dbl(&mut self.v[vi], INST_AMT, scale(base));
                }
                // the last LFO of that destination: its level from the instrument's
                0x0B | 0x0C => {
                    let mut k = lfos - 1;
                    while k >= 0 {
                        let o = LFO0 + LFO_W * k as usize;
                        if self.v[vi][o + L_DEST] == cv[9] {
                            let base = bank.dword(inst + 0x14 + (LFO_W * k as usize) as u32);
                            set_dbl(&mut self.v[vi], o + L_DEPTH, scale(base));
                            break;
                        }
                        k -= 1;
                    }
                }
                // its period: 0x28 the volume LFO's, 0x29 the pitch LFO's
                0x28 | 0x29 => {
                    let dest = if cv[9] == 0x28 { 0x0B } else { 0x0C };
                    let mut k = lfos - 1;
                    while k >= 0 {
                        let o = LFO0 + LFO_W * k as usize;
                        if self.v[vi][o + L_DEST] == dest {
                            let base = bank.dword(inst + 0x16 + (LFO_W * k as usize) as u32);
                            set_dbl(&mut self.v[vi], o + L_PERIOD, scale(base));
                            break;
                        }
                        k -= 1;
                    }
                }
                _ => {}
            }
        }
    }

    /// The per-slice control before the render: LFOs, the filter, the pitch (0x044F4E..0x0452C6). Returns nothing;
    /// leaves the slice's span in `SPAN`.
    #[cold]
    fn control(&mut self, vi: usize) {
        let vi = vi & 0xF;
        let mut bend = s16(self.v[vi][BEND]);
        {
            let w = &mut self.v[vi];
            set_dbl(w, VOL_LFO, 0x1000);
            let res = udbl(w, INST_RES);
            set_dbl(w, FILT_RES, res);
            let amt = udbl(w, INST_AMT);
            set_dbl(w, FILT_AMT, amt);
            if dbl(w, INST_FREQ) <= 0 {
                set_dbl(w, FILT_FREQ, 0);
            }
        }
        let n = s16(self.v[vi][LFO_COUNT]);
        let sus = sustaining(&self.v[vi]);
        for k in 0..n.max(0) as usize {
            let o = LFO0 + LFO_W * k;
            if o + LFO_W > VW {
                break;
            }
            self.envelope(vi, o + L_ENV, sus);
            let w = &self.v[vi];
            if dbl(w, o + L_DEPTH) == 0 && dbl(w, o + L_OFFSET) == 0 {
                continue;
            }
            let (lvl, sdl, time, per) = (
                dbl(w, o + L_ENV + E_LEVEL),
                udbl(w, o + L_ENV + E_SUSTAIN),
                dbl(w, o + L_TIME),
                dbl(w, o + L_PERIOD),
            );
            let depth = if lvl >= 0 {
                (mul32(lvl >> 1, (sdl >> 1).cast_signed()).cast_unsigned() >> 14).cast_signed()
            } else {
                (mul32(lvl.wrapping_neg() >> 1, (sdl >> 1).cast_signed()).cast_unsigned() >> 14)
                    .cast_signed()
                    .wrapping_neg()
            };
            let mut t = time.wrapping_add(SLICE_US);
            set_dbl(&mut self.v[vi], o + L_TIME, t.cast_unsigned());
            let mut v = if per != 0 {
                if per < t {
                    t = t.wrapping_sub(per);
                    set_dbl(&mut self.v[vi], o + L_TIME, t.cast_unsigned());
                }
                if 0x200 < per {
                    let ph = self.sdiv(t.wrapping_shl(7), per >> 9);
                    set_dbl(&mut self.v[vi], o + L_PHASE, ph.cast_unsigned());
                }
                let w = &self.v[vi];
                let amp = mul32(dbl(w, o + L_DEPTH), depth) >> 16;
                mul32(lfo_wave(w[o + L_SHAPE], dbl(w, o + L_PHASE)), amp) >> 16
            } else {
                0
            };
            let w = &mut self.v[vi];
            v = v.wrapping_add(mul32(dbl(w, o + L_OFFSET), depth) >> 16);
            match w[o + L_DEST] {
                0x0C => bend = bend.wrapping_add(v),
                0x0A => {
                    let x = dbl(w, FILT_AMT).wrapping_add(v);
                    set_dbl(w, FILT_AMT, x.cast_unsigned());
                }
                0x0B => {
                    let x = dbl(w, VOL_LFO).wrapping_add(v);
                    set_dbl(w, VOL_LFO, x.cast_unsigned());
                }
                0x0F => {
                    let base = dbl(w, INST_FREQ);
                    let x = if base > 0 { base.wrapping_sub(v) } else { v };
                    set_dbl(w, FILT_FREQ, x.cast_unsigned());
                }
                0x10 => {
                    let x = dbl(w, FILT_RES).wrapping_add(v);
                    set_dbl(w, FILT_RES, x.cast_unsigned());
                }
                _ => {}
            }
        }
        let w = &mut self.v[vi];
        if dbl(w, INST_FREQ) <= 0 {
            // the filter follows the key: miniBAE's table by (key - base) semitones and the bend
            let idx = ((s16(w[KEY]) - s16(w[INST_FREQ + 1]))
                .wrapping_shl(8)
                .wrapping_add(bend)
                .wrapping_add(0x80))
                >> 8;
            // [D] a key past the table reads the DSP's memory after it (the globals): 0 here
            let add = usize::try_from(idx)
                .ok()
                .and_then(|i| FILTER_KEY.get(i))
                .map_or(0, |&b| u32::from(b) << 8);
            let x = udbl(w, FILT_FREQ).wrapping_add(add & 0xFFFF);
            set_dbl(w, FILT_FREQ, x);
        }
        if s16(w[BEND_SEEN]) != bend || w[SPAN] == 0 {
            if s16(w[BEND_SEEN]) != bend {
                w[BEND_SEEN] = bend as u16;
                // the key << 8 as a 16-bit word: a key past 127 wraps negative [C: 0x0451C5]
                let mut b = bend.wrapping_add(i32::from(((w[PLAY_KEY] as u32) << 8) as u16 as i16));
                if b < -0x1800 {
                    b += 0xC00;
                    if b < -0x1800 {
                        b += 0xC00;
                        if b < -0x1800 {
                            b = -0x1800;
                        }
                    }
                } else if b > 0x8C00 {
                    b -= 0xC00;
                    if b > 0x8C00 {
                        b -= 0xC00;
                        if b > 0x8C00 {
                            b -= 0xC00;
                            if b > 0x8C00 {
                                b = 0xC00;
                            }
                        }
                    }
                }
                let p = pitch(((b >> 8) + 24).clamp(0, 191) as usize);
                let p = fixmul(p, fine(((b as u32 & 0xFE) >> 1) as usize));
                let p = fixmul(udbl(w, RATE), p);
                set_dbl(w, PITCH_W, p);
                w[SPAN] = 0;
            }
            let step = step_of(udbl(w, PITCH_W), self.g.rate);
            let span = mul32(step.cast_signed(), i32::from(self.g.slice) + 1)
                .cast_unsigned()
                .wrapping_add(0xFFF)
                >> 12;
            w[SPAN] = span as u16;
        }
    }

    /// A voice's slice (0x044F3C): control, envelope, render into the slice's `mix`, end.
    #[cold]
    pub(crate) fn serve<B: Bank + ?Sized>(&mut self, bank: &B, vi: usize, mix: &mut [i32; SLICE]) {
        let vi = vi & 0xF;
        if self.v[vi][MODE] == 1 {
            return;
        }
        self.wheel_curves(bank, vi);
        self.control(vi);
        let w = &self.v[vi];
        let span = u32::from(w[SPAN]);
        let mut pos = udbl(w, PHASE) >> 12;
        let length = u32::from(w[SAMPLE_END + 1].wrapping_sub(w[SAMPLE + 1]));
        let sus = sustaining(w);
        self.envelope(vi, ADSR, sus);
        let w = &mut self.v[vi];
        let l = fixmul(udbl(w, ADSR + E_LEVEL), udbl(w, ADSR + E_SUSTAIN)) as u16;
        w[LEVEL] = l;
        w[ENV] = l;
        if dbl(w, VOL_LFO) >= 0 {
            w[LEVEL] = (mul32(s16(w[LEVEL]), dbl(w, VOL_LFO)) >> 12) as u16;
        }
        let loop_end = udbl(w, LOOP_END);
        let mut ac1 = 0u32;
        if loop_end == 0 {
            if length < pos {
                pos = length;
            }
        } else {
            let off = loop_end.wrapping_sub(udbl(w, SAMPLE));
            ac1 = if length >= off { off } else { 0 };
            if length < pos {
                pos = length;
                ac1 = 0;
            }
        }
        let sah = w[FLAGS2] & 0x4000 != 0;
        let one_release = dbl(w, ADSR + E_TIMES) == 0 && w[ADSR + E_KINDS] == 3 && !sah;
        let oneshot = if one_release {
            if w[MODE] == 3 {
                if w[DECAY_LEFT] == 0 {
                    w[LEVEL] = 0;
                    w[ENV] = 0;
                }
                true
            } else {
                ac1 == 0
            }
        } else if w[MODE] == 3 {
            ac1 == 0 || ((w[ADSR + E_MODE] == 3 || w[ADSR + E_MODE] == 6) && !sah)
        } else {
            ac1 == 0
        };
        let looping = !oneshot && span.wrapping_add(pos) >= ac1;
        let alive = self.render(bank, vi, looping, mix);
        if !alive {
            self.v[vi][MODE] = 0;
            self.voice_done(vi);
            return;
        }
        let w = &mut self.v[vi];
        if w[MODE] != 3 {
            return;
        }
        if dbl(w, ADSR + E_TIMES) == 0 && w[ADSR + E_KINDS] == 3 {
            if w[DECAY_LEFT] == 0 {
                w[MODE] = 0;
                self.voice_done(vi);
            } else {
                w[DECAY_LEFT] = w[DECAY_LEFT].wrapping_sub(1);
            }
            return;
        }
        if w[ADSR + E_MODE] == 3 {
            if dbl(w, ADSR + E_LEVEL) < 0x100 || udbl(w, ADSR + E_SUSTAIN) < 0x100 {
                w[MODE] = 0;
                self.voice_done(vi);
            }
            return;
        }
        if udbl(w, ADSR + E_SUSTAIN) == 0 {
            w[MODE] = 0;
            self.voice_done(vi);
        }
        let w = &mut self.v[vi];
        if udbl(w, ADSR + E_SUSTAIN) < 0x800 {
            set_dbl(w, ADSR + E_SUSTAIN, 0);
        }
    }

    /// Renders the voice's slice into the mix (the drivers `0x0473B6` and `0x0474B1` and their loops). False when a
    /// one-shot sample ran out (the loop frees the voice).
    #[cold]
    fn render<B: Bank + ?Sized>(&mut self, bank: &B, vi: usize, looping: bool, mix: &mut [i32; SLICE]) -> bool {
        let vi = vi & 0xF;
        let w = self.v[vi];
        let filtered = (dbl(&w, FILT_AMT) != 0 || dbl(&w, FILT_RES) != 0) && (w[PEDAL] & 0x0F00) == 0x0100;
        let step = step_of(udbl(&w, PITCH_W), self.g.rate);
        let base = udbl(&w, SAMPLE);
        let (end, looplen) = if looping {
            let e = udbl(&w, LOOP_END);
            (
                e.wrapping_shl(12).wrapping_sub(base.wrapping_shl(12)),
                e.wrapping_shl(12).wrapping_sub(udbl(&w, LOOP_START).wrapping_shl(12)),
            )
        } else {
            (
                udbl(&w, SAMPLE_END)
                    .wrapping_sub(base)
                    .wrapping_shl(12)
                    .wrapping_sub(0x1000),
                0,
            )
        };
        let amp0 = dbl(&w, AMP);
        let target = (mul32(dbl(&w, NOTE_VOL), s16(w[LEVEL])).cast_unsigned() >> 6).cast_signed();
        let mut cur = Cursor {
            samples: SampleReader::new(bank, base),
            phase: udbl(&w, PHASE),
            end,
            looplen,
            looping,
            step,
        };
        // the slice's samples in groups of four, the amplitude stepped after each group: one loop over the samples
        // (not a loop of groups, whose four-sample body the compiler would repeat: the web module's size)
        let n = usize::from(self.g.slice) & !3;
        if !filtered || (w[PEDAL] & 0x0FFF) >= 0x200 {
            let inc = self.sdiv(target.wrapping_sub(amp0), 40) >> 4;
            let mut amp = amp0 >> 4;
            for (i, m) in mix.iter_mut().enumerate().take(n) {
                let Some(x) = cur.next() else { return false };
                *m = m.wrapping_add(mul32(x, amp) >> 4);
                if i & 3 == 3 {
                    amp = amp.wrapping_add(inc);
                }
            }
            let w = &mut self.v[vi];
            set_dbl(w, PHASE, cur.phase);
            set_dbl(w, AMP, amp.wrapping_shl(4).cast_unsigned());
            return true;
        }
        // the filter's coefficients (0x0474B1)
        let w = &mut self.v[vi];
        let mut freq = dbl(w, FILT_FREQ);
        if freq < 0x200 {
            freq = 0x200;
            set_dbl(w, FILT_FREQ, 0x200);
        } else if freq > 0x7F00 {
            freq = 0x7F00;
            set_dbl(w, FILT_FREQ, 0x7F00);
        }
        if dbl(w, FILT_F0) == 0 {
            set_dbl(w, FILT_F0, freq.cast_unsigned());
        }
        let res = dbl(w, FILT_RES).clamp(0, 0x100);
        set_dbl(w, FILT_RES, res.cast_unsigned());
        let amt = dbl(w, FILT_AMT);
        let amt = if amt < -0xFF {
            -0xFF
        } else if amt >= 0x100 {
            0xFF
        } else {
            amt
        };
        set_dbl(w, FILT_AMT, amt.cast_unsigned());
        let a8 = amt.wrapping_shl(8);
        let (c2, feedback) = if a8 >= 0 {
            let c2 = !(a8 as u16);
            (c2, (mul32(s16(c2), res) >> 9).wrapping_neg())
        } else {
            ((a8 as u16).wrapping_sub(1), 0)
        };
        let c1 = s16((a8 >> 1) as u16);
        let c2u = i32::from(c2);
        let target = (mul32(dbl(w, NOTE_VOL), s16(w[LEVEL])).cast_unsigned() >> 6).cast_signed();
        let mut amp = dbl(w, AMP);
        let mut z = s16(w[FILT_Z]);
        let delay_len = (freq >> 8) as usize;
        let inc = self.sdiv(target.wrapping_sub(amp), 40);
        let w = &mut self.v[vi];
        if res == 0 {
            let mut prev_low = 0i32;
            for (i, m) in mix.iter_mut().enumerate().take(n) {
                let Some(x) = cur.next() else { return false };
                let x = x >> 6;
                let acc = i64::from(c1) * i64::from(z) + i64::from(x) * i64::from(c2u);
                z = ((acc - i64::from(prev_low)) >> 16) as u16 as i16 as i32;
                prev_low = (acc & 0xFFFF) as i32;
                let y = i64::from((acc >> 16) as u16 as i16);
                *m = m.wrapping_add(((y * i64::from(amp)) >> 2) as i32);
                if i & 3 == 3 {
                    amp = amp.wrapping_add(inc);
                }
            }
        } else {
            // the resonant loop (0x8510A5): the delay line's read index restarts at each group of four [C]
            for (i, m) in mix.iter_mut().enumerate().take(n) {
                let Some(x) = cur.next() else { return false };
                let k = i & 3;
                let x = x >> 6;
                let x16 = i64::from(x as u16 as i16);
                let tap = i64::from(s16(w[DELAY + k]));
                let acc = x16 * i64::from(c2u) + tap * i64::from(feedback) + i64::from(z) * i64::from(c1);
                let y = acc >> 16;
                let y16 = y as u16;
                w[DELAY + ((k + delay_len) & 0x7F)] = y16;
                let ys = i64::from(y16 as i16);
                z = (y - (ys >> 9)) as u16 as i16 as i32;
                *m = m.wrapping_add(((ys * i64::from(amp)) >> 2) as i32);
                if k == 3 {
                    amp = amp.wrapping_add(inc);
                }
            }
        }
        w[FILT_Z] = z as u16;
        set_dbl(w, PHASE, cur.phase);
        set_dbl(w, AMP, amp.cast_unsigned());
        true
    }

    /// Starts a note on a voice (0x045889): the instrument (a split of it when it has splits), its sample, loop,
    /// pitch, envelope and LFOs copied, the curves applied, the voice stamped. Nothing when the instrument has no
    /// sample for the key or no voice is free (`lists::find_voice`).
    #[cold]
    pub(crate) fn start_note<B: Bank + ?Sized>(
        &mut self,
        bank: &B,
        ch: usize,
        track: u16,
        note: u16,
        vel: u16,
        iid: u16,
    ) {
        let s = &self.s;
        let mut vv = u32::from(VELOCITY[0x7F - usize::from(vel & 0x7F)]).cast_signed();
        let note_i = s16(note);
        let mut play = note_i;
        let remap = if usize::from(iid) < 0x300 {
            s[so::REMAP + usize::from(iid)]
        } else {
            0
        };
        let inst = s.get(so::INSTR + usize::from(remap)).copied().unwrap_or(0);
        if inst == 0 {
            return;
        }
        let inst = u32::from(inst);
        let root = bank.word(inst + 2);
        if root != 0 {
            play = note_i - s16(root) + 60;
        }
        let flags0 = bank.word(inst + 6);
        let mut split_tries = 0u32;
        let mut rec = [0u16; REC_W];
        let rec_at;
        if flags0 & 0x2000 != 0 {
            let n = bank.word(inst + 0x201);
            let mut found = None;
            for sp in 0..u32::from(n) {
                let mut e = [0u16; 6];
                bank.words(inst + 0x202 + 6 * sp, &mut e);
                let (lo, hi) = (i32::from(e[0] >> 8), i32::from(e[0] & 0xFF));
                if play >= lo && hi >= play && e[5] != 0 {
                    found = Some(u32::from(e[5]));
                    break;
                }
                split_tries += 1;
            }
            let Some(at) = found else { return };
            rec_at = at;
            bank.words(at, &mut rec);
            if rec[6] & 0x40 != 0 {
                if rec[2] != 0 {
                    play = note_i - s16(rec[2]) + 60;
                }
                play = play - s16(rec[4]) + 60;
                vv = self.sdiv(mul32(s16(rec[5]), vv), 100);
            } else if rec[2] != 0 {
                play = note_i - s16(rec[2]) + 60;
            }
        } else {
            rec_at = inst;
            bank.words(inst, &mut rec);
            if rec[6] & 0x40 != 0 {
                play = play - s16(rec[4]) + 60;
                vv = self.sdiv(mul32(s16(rec[5]), vv), 100);
            }
        }
        let _ = rec_at;
        let rflags = rec[6];
        let (mut loop_start, mut loop_end) = (udbl(&rec, 0x20E), udbl(&rec, 0x210));
        let frames = udbl(&rec, 0x20C);
        if rflags & 0x8000 != 0
            || loop_start == loop_end
            || loop_end < loop_start
            || frames < loop_end
            || loop_end.wrapping_sub(loop_start) < 20
        {
            loop_start = 0;
            loop_end = 0;
        }
        let v32 = (mul32(vv, self.g.scale).cast_unsigned() >> 8).cast_signed();
        let nvol = self.note_volume(ch, v32);
        let alloc = self.find_voice(ch, iid, nvol);
        let Some(vi) = alloc else { return };
        let vi = vi & 0xF;
        let s_c20 = udbl(&self.s, so::BASE_SAMPLES);
        let sm = self.s[so::MODW + ch];
        let sb = self.s[so::BEND + ch];
        let ssus = self.s[so::SUSTAIN + ch];
        let transpose = self.s[so::TRANSPOSE];
        let w = &mut self.v[vi];
        *w = [0; VW];
        w[MODE] = 1;
        w[INST] = inst as u16;
        w[SONG] = 1;
        w[ENV] = 6;
        let sample = u32::from(rec[0x217]).wrapping_add(s_c20);
        set_dbl(w, SAMPLE, sample);
        set_dbl(w, SAMPLE_END, sample.wrapping_add(frames));
        w[CH] = ch as u16;
        w[TRACK] = track;
        w[ADSR..ADSR + 0x32].copy_from_slice(&rec[0x19E..0x19E + 0x32]);
        w[FLAGS2] = (w[FLAGS2] & 0xBFFF) | ((rflags & 0x200) << 5);
        let lfos = rec[8];
        w[LFO_COUNT] = lfos;
        for k in 0..usize::from(lfos).min(4) {
            let (o, r) = (LFO0 + LFO_W * k, 0x12 + LFO_W * k);
            w[o..o + LFO_W].copy_from_slice(&rec[r..r + LFO_W]);
        }
        if rflags & 0x4000 != 0 {
            w[PLAY_KEY] = 0;
            set_dbl(w, PITCH_W, 0x1_0000);
        } else {
            let mut key = if rec[6] & 0x40 != 0 {
                play
            } else {
                play - s16(rec[0x206]) + 60
            };
            while key < -24 {
                key += 12;
            }
            while key > 144 {
                key -= 12;
            }
            w[PLAY_KEY] = key as u16;
            set_dbl(w, PITCH_W, pitch((key + 24) as usize));
        }
        if rflags & 0x0100 != 0 {
            let f = rate_factor(udbl(&rec, 0x214) >> 2);
            set_dbl(w, RATE, f);
            let p = fixmul(f, udbl(w, PITCH_W));
            set_dbl(w, PITCH_W, p);
        } else {
            set_dbl(w, RATE, 0x1_0000);
        }
        if loop_end.wrapping_sub(loop_start) != 0 {
            set_dbl(w, LOOP_START, sample.wrapping_add(loop_start));
            set_dbl(w, LOOP_END, sample.wrapping_add(loop_end));
        }
        w[DECAY_LEFT] = 8;
        w[SPAN] = 0;
        set_dbl(w, PHASE, 0);
        w[IID] = iid;
        w[KEY] = note;
        w[TRANSPOSE] = transpose;
        w[VEL] = vv as u16;
        set_dbl(w, NOTE_VOL, nvol.cast_unsigned());
        for (dst, src) in [
            (INST_FREQ, 0x0C),
            (INST_RES, 0x0E),
            (INST_AMT, 0x10),
            (FILT_FREQ, 0x0C),
            (FILT_RES, 0x0E),
            (FILT_AMT, 0x10),
        ] {
            let x = udbl(&rec, src);
            set_dbl(w, dst, x);
        }
        w[BEND] = sb;
        w[MODW] = sm;
        w[BEND_SEEN] = 0;
        w[MODW_SEEN] = 0;
        w[PEDAL] = (w[PEDAL] & 0xF0FF) | ((rec[0x207] & 0xF) << 8);
        if ssus != 0 {
            w[PEDAL] = (w[PEDAL] & 0x1FFF) | 0x1000;
        } else {
            w[PEDAL] &= 0x0FFF;
        }
        self.note_curves(&rec, vi, ch, note, vv, split_tries);
        let w = &mut self.v[vi];
        if dbl(w, ADSR + E_TIMES) == 0 {
            let l = udbl(w, ADSR + E_LEVELS);
            set_dbl(w, ADSR + E_LEVEL, l);
            w[LEVEL] = w[ADSR + E_LEVELS + 1];
            let a = mul32(dbl(w, NOTE_VOL), s16(w[LEVEL])).cast_unsigned() >> 6;
            set_dbl(w, AMP, a);
        } else {
            set_dbl(w, AMP, 0);
            set_dbl(w, AMP + 2, 0);
        }
        let stamp = self.stamp_base().wrapping_add(self.g.serial);
        set_dbl(&mut self.v[vi], STAMP, stamp);
        self.g.serial = self.g.serial.wrapping_add(1);
        self.v[vi][MODE] = 4;
    }

    /// The instrument's curves at the start (0x045D45..0x0461C5): each maps a source (velocity, key, the split
    /// index, the modulation wheel) through its points to a scalar that scales a target of the voice.
    #[cold]
    fn note_curves(&mut self, rec: &[u16; REC_W], vi: usize, ch: usize, note: u16, vv: i32, split_tries: u32) {
        let vi = vi & 0xF;
        let count = rec[9];
        for c in 0..usize::from(count) {
            let at = 0x1D0 + 12 * c;
            if at + 12 > REC_W {
                break;
            }
            let cv = &rec[at..at + 12];
            let val: u32 = match cv[8] {
                0x0B => vv.cast_unsigned(),
                0x0C => u32::from(note),
                0x31 => split_tries,
                0x32 => u32::from(self.s[so::MODW + ch]),
                _ => 0,
            };
            let scalar = self.curve(cv, val);
            let sc = scalar.cast_signed();
            let w = &mut self.v[vi];
            let scale_at = |w: &mut Voice, o: usize| {
                let x = mul32(dbl(w, o), sc).cast_unsigned() >> 8;
                set_dbl(w, o, x);
            };
            let lfos = s16(w[LFO_COUNT]).clamp(0, 4) as usize;
            match cv[9] {
                // an LFO's period, the first of that destination: 0x29 the pitch LFO's, 0x28 the volume LFO's
                0x29 | 0x28 => {
                    let dest = if cv[9] == 0x29 { 0x0C } else { 0x0B };
                    if let Some(k) = (0..lfos).find(|&k| w[LFO0 + LFO_W * k + L_DEST] == dest) {
                        scale_at(w, LFO0 + LFO_W * k + L_PERIOD);
                    }
                }
                // an LFO's level, the last of that destination
                0x0C | 0x0B => {
                    if let Some(k) = (0..lfos).rev().find(|&k| w[LFO0 + LFO_W * k + L_DEST] == cv[9]) {
                        scale_at(w, LFO0 + LFO_W * k + L_DEPTH);
                    }
                }
                // the sustain's decay: its first sustain stage with a level below 0 (a decay time)
                0x02 => {
                    for i in 0..super::opaque(8) {
                        let i = i & 7;
                        if w[ADSR + E_KINDS + i] != 2 {
                            continue;
                        }
                        let o = ADSR + E_LEVELS + 2 * i;
                        let lvl = dbl(w, o);
                        if lvl >= 0 {
                            continue;
                        }
                        let sc4 = (sc.cast_unsigned() >> 2).cast_signed();
                        let x = if lvl < -50 {
                            (mul32(lvl, sc4).wrapping_neg().cast_unsigned() >> 6)
                                .cast_signed()
                                .wrapping_neg()
                        } else {
                            let t = LOG_TIME.get(usize::from(w[o + 1].wrapping_neg())).copied().unwrap_or(0);
                            (mul32(t.cast_signed(), sc4).cast_unsigned() >> 6)
                                .cast_signed()
                                .wrapping_neg()
                        };
                        set_dbl(w, o, x.cast_unsigned());
                        break;
                    }
                }
                // the release's time: the first last stage's, else the stage before it
                0x06 => {
                    if let Some(i) = (1..super::opaque(8))
                        .map(|i| i & 7)
                        .find(|&i| w[ADSR + E_KINDS + i] == 3)
                    {
                        let o = ADSR + E_TIMES + 2 * i;
                        if dbl(w, o) > 0 {
                            scale_at(w, o);
                        } else {
                            scale_at(w, o - 2);
                        }
                    }
                }
                // the sustain's level: the first sustain stage's, else the stage before it
                0x2E => {
                    if let Some(i) = (1..super::opaque(8))
                        .map(|i| i & 7)
                        .find(|&i| w[ADSR + E_KINDS + i] == 2)
                    {
                        let o = ADSR + E_LEVELS + 2 * i;
                        if dbl(w, o) > 0 {
                            scale_at(w, o);
                        } else {
                            scale_at(w, o - 2);
                        }
                    }
                }
                // the sample's start offset
                0x30 => set_dbl(w, PHASE, scalar.wrapping_shl(12)),
                0x0A => scale_at(w, INST_AMT),
                0x2A => scale_at(w, NOTE_VOL),
                // the attack's time: the first stage's, or the second's when the first is instant
                0x2B => {
                    if dbl(w, ADSR + E_TIMES) == 0 {
                        scale_at(w, ADSR + E_TIMES + 2);
                    } else {
                        scale_at(w, ADSR + E_TIMES);
                    }
                }
                // the first stage's level, when the second is below it
                0x2C if dbl(w, ADSR + E_LEVELS + 2) < dbl(w, ADSR + E_LEVELS) => scale_at(w, ADSR + E_LEVELS),
                _ => {}
            }
        }
    }
}

/// The render's walk through a sample: its window of the bank (refilled when the position leaves it), the phase
/// (20.12), the end and the loop's length.
struct Cursor<'a, B: Bank + ?Sized> {
    samples: SampleReader<'a, B>,
    phase: u32,
    end: u32,
    looplen: u32,
    looping: bool,
    step: u32,
}

impl<B: Bank + ?Sized> Cursor<'_, B> {
    /// The next output sample's input: the phase wrapped to the loop at its end, or the sample run out (`None`); the
    /// two words around the phase interpolated linearly, `s0 + ((s1 - s0) * frac) >> 12`; the phase stepped. Out of
    /// line: the render's three loops share it.
    #[inline(never)]
    fn next(&mut self) -> Option<i32> {
        if self.phase >= self.end {
            if !self.looping {
                return None;
            }
            self.phase = self.phase.wrapping_sub(self.looplen);
        }
        let i = self.phase >> 12;
        let s0 = self.samples.at(i);
        let s1 = self.samples.at(i.wrapping_add(1));
        let x = (((s1 - s0) * (self.phase & 0xFFF).cast_signed()) >> 12) + s0;
        self.phase = self.phase.wrapping_add(self.step);
        Some(x)
    }
}

struct SampleReader<'a, B: Bank + ?Sized> {
    bank: &'a B,
    /// The sample's first word (`0x200000 +` its bank word).
    base: u32,
    lo: u32,
    buf: [i16; 256],
    valid: bool,
}

impl<'a, B: Bank + ?Sized> SampleReader<'a, B> {
    fn new(bank: &'a B, base: u32) -> Self {
        SampleReader {
            bank,
            base,
            lo: 0,
            buf: [0; 256],
            valid: false,
        }
    }

    /// Word `i` of the sample, signed.
    fn at(&mut self, i: u32) -> i32 {
        if !self.valid || i < self.lo || i >= self.lo.wrapping_add(256) {
            self.fill(i);
        }
        i32::from(self.buf[(i.wrapping_sub(self.lo) & 0xFF) as usize])
    }

    /// The window from word `i` (out of line: the render's loops read through [`SampleReader::at`] at every step).
    #[cold]
    #[inline(never)]
    fn fill(&mut self, i: u32) {
        self.lo = i;
        let mut raw = [0u16; 256];
        // the DSP's sample address `0x200000 + w` reads bank word `w` [C]; past the bank, 0
        self.bank.words(self.base.wrapping_add(i) & 0xFFFF, &mut raw);
        for (d, s) in self.buf.iter_mut().zip(raw) {
            *d = s.cast_signed();
        }
        self.valid = true;
    }
}
