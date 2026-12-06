// SPDX-License-Identifier: MPL-2.0

//! v4's music path (the audio frame's handler): the synthesiser's 16 kHz words (family A's after its audio server's
//! stages) to the earpiece's 40 kHz words, as the DSP's code computes them **\[C\]** (every frame's five words from the
//! four samples of each of LLE mode's own reads, the start-up tune and a Gallery tone on the six builds, `hle_audio
//! against-lle`, criterion 2a) — then to the mixer's 16 kHz as the machine's codec model brings the earpiece's words
//! there. Its state carries from song to song, as the DSP's (set up once with the audio interface: a song's load leaves
//! it, `super::AudioServer::load`).
//!
//! - **Every other frame** v4 takes four samples of the music ring and interpolates them (`0x1E826` on 04.08, the
//!   same routine at `0x1B340` on RM-37 03.10) into twelve words added into its buffer — a polyphase FIR of 60
//!   coefficients, five phases of 12 taps over a 29-word history read at a stride of 2 — the frame taking the
//!   buffer's first five words and the next frame the following five; then the buffer's last two words move to its
//!   start and the rest are cleared. On 06.34 the four samples are halved before the interpolation and its words
//!   doubled, saturated, after (`0x01D6F7`, `0x01D751`).
//! - **While another of v4's sources sounds** (a tone), each word is the rounded half of the music's and the tone's
//!   (`0x01D69A`) — the model halves the music's, the tone sounding on its own voice **\[S\]**.
//! - **The dither**: a constant, its sign alternating word by word (`±0x733` on RH-20, `±0x16C8` on RM-37), added
//!   and saturated (`0x01D6CC`); then **the gain**: each word times a constant (`MPYM` with FRCT, the high word:
//!   `0x2D4F`, 0.354, on RH-20; `0x32D6`, 0.397, on RM-37) (`0x01D6E3`).
//! - **To the mixer** (the machine's, not the DSP's): the codec model's two short filters over each frame's five words
//!   and the frame before (`ngfxe_ip_upp::uif::codec::earpiece_pair`: `[1 2 2 2 2 1] / 10` and `[1 2 2 2 2 2 1] / 12`,
//!   both 0 at 20 kHz, the dither's), two mixer samples a frame **\[S\]** — the same arithmetic, so HLE mode's `dsp`
//!   source is what LLE mode's is for the same words: a copy, as this layer may not reach the IP blocks' models, held
//!   equal by the trials' `hle_audio` (`v4_mixer_pair_is_the_codec_models`).

use crate::c55x::{hi16, sat16, sat32};

/// The interpolator's coefficients (`BKC`).
pub const COEFS: usize = 60;
/// Its history (`BK03`).
pub const HIST: usize = 29;
/// Its buffer: ten words a call and the two it carries.
pub const BUF: usize = 12;
/// Samples a call.
pub const IN: usize = 4;
/// Words a frame.
pub const FRAME: usize = 5;
/// Taps a phase (`1 + (CSR + 1) + 1`).
const TAPS: usize = 12;
/// Phases (`BRC1 + 1`).
const PHASES: usize = 5;

/// v4's music path's constants for a build (its code's) and the interpolator's coefficients (its image's).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct V4Consts {
    /// The interpolator's coefficients.
    pub coefs: [i16; COEFS],
    /// The dither's magnitude.
    pub dither: i16,
    /// The gain.
    pub gain: i16,
    /// The samples halved before the interpolation and its words doubled after.
    pub halve: bool,
}

impl Default for V4Consts {
    fn default() -> V4Consts {
        V4Consts {
            coefs: [0; COEFS],
            dither: 0,
            gain: 0,
            halve: false,
        }
    }
}

/// v4's music path's state.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct V4 {
    /// The history (circular).
    pub hist: [i16; HIST],
    /// The history's write index.
    pub w: u8,
    /// The buffer.
    pub buf: [i16; BUF],
    /// The dither's sign for the next word: 1 positive.
    pub plus: bool,
    /// The earpiece's words of the frame before (the mixer's filters' history).
    pub prev: [i16; FRAME],
    /// The constants.
    pub k: V4Consts,
}

impl Default for V4 {
    fn default() -> V4 {
        V4 {
            hist: [0; HIST],
            w: 0,
            buf: [0; BUF],
            plus: true,
            prev: [0; FRAME],
            k: V4Consts::default(),
        }
    }
}

impl V4 {
    /// `0x1E826`: four samples into the history, the twelve words added into the buffer.
    fn interpolate(&mut self, x: [i16; IN]) {
        let m = |i: i64| -> usize { i.rem_euclid(HIST as i64) as usize };
        // the read index is the write index before the copy (`*0xFB` = `*0xFC`), AR3 two further
        let start = i64::from(self.w);
        for (i, &v) in x.iter().enumerate() {
            self.hist[m(start + i as i64)] = if self.k.halve { v >> 1 } else { v };
        }
        self.w = m(start + IN as i64) as u8;
        let (mut ar0, mut ar3) = (start, start + 2);
        let mut cdp: usize = 0;
        let (mut ar7, mut ar6): (i64, i64) = (2, 7);
        for dir in [1i64, -1] {
            for _ in 0..PHASES {
                let (mut a0, mut a1) = (0i64, 0i64);
                for t in 0..TAPS {
                    let c = i64::from(self.k.coefs[cdp]);
                    a0 = sat32(a0 + 2 * i64::from(self.hist[m(ar0)]) * c);
                    a1 = sat32(a1 + 2 * i64::from(self.hist[m(ar3)]) * c);
                    let step = if t + 1 < TAPS { -2 } else { 22 };
                    ar0 += step;
                    ar3 += step;
                    cdp = (cdp as i64 + dir).rem_euclid(COEFS as i64) as usize;
                }
                let (i7, i6) = (ar7 as usize, ar6 as usize);
                a0 = sat32(a0 + (i64::from(self.buf[i7]) << 16));
                a1 = sat32(a1 + (i64::from(self.buf[i6]) << 16));
                self.buf[i7] = hi16(a0);
                self.buf[i6] = hi16(a1);
                ar7 += 1;
                ar6 += 1;
            }
            ar0 -= 1;
            ar3 -= 1;
            ar7 -= 7;
            ar6 -= 7;
            if dir == 1 {
                cdp = (cdp + COEFS - 1) % COEFS;
            }
        }
    }

    /// A frame's five words from the buffer at `at` (the music's, doubled and saturated on a halving build), halved
    /// while a tone sounds; then the dither and the gain: the earpiece's words.
    fn frame(&mut self, at: usize, tone: bool) -> [i16; FRAME] {
        core::array::from_fn(|i| {
            let v = i64::from(self.buf[at + i]);
            let a = if self.k.halve { sat32(v << 17) } else { v << 16 };
            let a = if tone { a >> 1 } else { a };
            let w = hi16(sat32(a + 0x8000));
            // the dither, then the gain
            let d = if self.plus {
                self.k.dither
            } else {
                self.k.dither.wrapping_neg()
            };
            self.plus = !self.plus;
            let w = sat16(i64::from(w) + i64::from(d));
            hi16(2 * i64::from(w) * i64::from(self.k.gain))
        })
    }

    /// The mixer's two samples of a frame (the codec model's filters, `ngfxe_ip_upp::uif::codec::earpiece_pair`).
    fn mixer_pair(&mut self, cur: [i16; FRAME]) -> [i16; 2] {
        let w = |j: i32| -> i32 {
            if j < 0 {
                i32::from(self.prev[(j + FRAME as i32) as usize])
            } else {
                i32::from(cur[j as usize])
            }
        };
        let y0 = (w(-5) + 2 * (w(-4) + w(-3) + w(-2) + w(-1)) + w(0)) / 10;
        let y1 = (w(-3) + 2 * (w(-2) + w(-1) + w(0) + w(1) + w(2)) + w(3)) / 12;
        self.prev = cur;
        [y0 as i16, y1 as i16]
    }

    /// A slice of 16 kHz words (a multiple of four) through v4 to the mixer: `out` two samples a frame (as many as
    /// `x` has), the earpiece's words, five a frame, to `words` when given (two and a half times as many).
    pub fn run(&mut self, x: &[i16], tone: bool, out: &mut [i16], mut words: Option<&mut [i16]>) {
        let mut o = 0;
        for g in x.chunks_exact(IN) {
            // two frames: the interpolation's, then the next's
            self.interpolate([g[0], g[1], g[2], g[3]]);
            for at in [0, FRAME] {
                let f = self.frame(at, tone);
                if let Some(ws) = words.as_deref_mut() {
                    ws[FRAME * o..FRAME * (o + 1)].copy_from_slice(&f);
                }
                let y = self.mixer_pair(f);
                out[2 * o] = y[0];
                out[2 * o + 1] = y[1];
                o += 1;
            }
            // the second frame's end: the carried words to the start, the rest cleared
            self.buf[0] = self.buf[10];
            self.buf[1] = self.buf[11];
            for b in &mut self.buf[2..] {
                *b = 0;
            }
        }
    }
}
