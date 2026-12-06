// SPDX-License-Identifier: MPL-2.0

//! A song made in code for tests (no firmware's bytes): the shared bank as the MCU would fill it — a Standard MIDI
//! File, a song descriptor naming it, one instrument (program 12) and its sample, a sine of 64 words a period, its
//! first period looped — laid out as the phone's bank is, as [`crate::synth`] reads it.
//!
//! The file (the HLE bench's): two tracks, division 96, 500,000 µs a quarter and 250,000 from tick 96 — A4
//! (key 69) from 0 to 0.5 s, its off a note-on of velocity 0 under running status, then A5 (key 81) from 0.5 s to
//! 0.75 s with a real note-off, the song over at 0.75 s. The instrument sustains at `0x2000` from its start and
//! releases over 50 ms; played at key `k` its sample's 64-word period sounds at `22050 · 2^((k − 60)/12) / 64` Hz
//! (miniBAE's rate, the key's pitch). The sample runs a period past its loop: the DSP takes a voice whose phase
//! stands past the sample's last frame at a slice's start for a one-shot that has run out (0x045352), and a loop
//! that ends on the last frame would end the note at the first slice whose last step oversteps it.

use alloc::vec;
use alloc::vec::Vec;

use super::fixed::set_dbl;

/// The descriptor's DSP word.
pub const DESC: u32 = 0x2000;
/// The instrument's DSP word.
pub const INSTRUMENT: u32 = 0x3000;
/// The sample's DSP word.
pub const SAMPLE: u32 = 0x4000;
/// The sample's period, words.
pub const PERIOD: usize = 64;
/// The sample's frames: two periods, the first looped.
pub const FRAMES: usize = 2 * PERIOD;

/// The file.
pub const SMF: &[u8] = &[
    b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 1, 0, 2, 0, 96, //
    b'M', b'T', b'r', b'k', 0, 0, 0, 18, //
    0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, // 500,000 us/q
    0x60, 0xFF, 0x51, 0x03, 0x03, 0xD0, 0x90, // 250,000 at 96
    0x60, 0xFF, 0x2F, 0x00, // end at 192
    b'M', b'T', b'r', b'k', 0, 0, 0, 25, //
    0x00, 0xC0, 0x0C, // program 12
    0x00, 0x90, 0x45, 0x64, // A4 on
    0x60, 0x45, 0x00, // running: off
    0x00, 0x51, 0x64, // running: A5 on
    0x60, 0x80, 0x51, 0x40, // A5 off at 192
    0x00, 0xB0, 0x07, 0x7F, // volume
    0x00, 0xFF, 0x2F, 0x00,
];

/// Byte offset in the bank image of DSP word `w`.
fn at(w: u32) -> usize {
    0x120 + (w as usize - 0x90) * 2
}

fn put(bank: &mut [u8], w: u32, words: &[u16]) {
    for (k, x) in words.iter().enumerate() {
        let o = at(w) + 2 * k;
        bank[o..o + 2].copy_from_slice(&x.to_be_bytes());
    }
}

/// An approximate `sin(2π i / n)` · `amp`: a parabola 4x(1 − x) per half period, in integer arithmetic (a float's
/// sine is not the same on every platform); close enough to a sine for a test's pitch.
fn sine(i: usize, n: usize, amp: i32) -> i16 {
    let x = (i % n) as i64 * 2 * 1024 / n as i64; // 0..2048 over the period
    let (x, sign) = if x < 1024 { (x, 1) } else { (x - 1024, -1) };
    (sign * i64::from(amp) * 4 * x * (1024 - x) / (1024 * 1024)) as i16
}

/// The bank image, MCU `0x000C0000..0x000CFFFF`, and the descriptor's DSP word; `voices` and `mix` the song's.
#[must_use]
pub fn bank(voices: u16, mix: u16) -> (Vec<u8>, u32) {
    let mut bank = vec![0u8; 0x1_0000];
    bank[0x120..0x120 + SMF.len()].copy_from_slice(SMF);
    // the song record
    let mut s = vec![0u16; 0xC26];
    s[0x00] = 1; // the handle
    s[0x01] = voices;
    s[0x02] = mix;
    set_dbl(&mut s, 0x0C, 0x1_0000);
    s[0x12] = 0x4000;
    s[0x1C] = 127;
    s[0x1E] = 0xFFFF;
    s[0x25] = 0x0090;
    set_dbl(&mut s, 0x26, SMF.len() as u32);
    for i in 0..0x300 {
        s[0x328 + i] = i as u16;
    }
    s[0x28 + 12] = INSTRUMENT as u16;
    for c in 0..16 {
        s[0x638 + c] = 0xFFFF;
    }
    put(&mut bank, DESC, &s);
    // the instrument: no splits, no filter, no LFO; sustain at 0x2000, a 50 ms release; its sample's first period
    // looped, through the release too (flag 0x200: else a released voice leaves its loop and plays the sample out)
    let mut r = vec![0u16; 0x218];
    r[6] = 0x0200;
    r[0x206] = 60;
    set_dbl(&mut r, 0x20C, FRAMES as u32);
    set_dbl(&mut r, 0x20E, 0);
    set_dbl(&mut r, 0x210, PERIOD as u32);
    r[0x217] = SAMPLE as u16;
    let e = 0x19E;
    set_dbl(&mut r, e + 6, 0x1_0000);
    set_dbl(&mut r, e + 8, 0x2000);
    set_dbl(&mut r, e + 0x18 + 2, 50_000);
    r[e + 0x28] = 2;
    r[e + 0x29] = 3;
    put(&mut bank, INSTRUMENT, &r);
    let smp: Vec<u16> = (0..=FRAMES).map(|i| sine(i, PERIOD, 8000).cast_unsigned()).collect();
    put(&mut bank, SAMPLE, &smp);
    (bank, DESC)
}
