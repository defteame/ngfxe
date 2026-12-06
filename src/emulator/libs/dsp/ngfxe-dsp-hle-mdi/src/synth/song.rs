// SPDX-License-Identifier: MPL-2.0

//! The song: its record (the descriptor the MCU writes into the shared bank, `0xC26` words, copied at the load and kept
//! as the DSP keeps it), its start (the Standard MIDI File's chunks walked, `0x043E53`), the sequencer (`0x043483`,
//! `0x04300C`) and every channel message and system exclusive the DSP acts on — SP-MIDI's maximum instantaneous
//! polyphony among them (`0x0437FB`) \[C\].
//!
//! **Parts**: this file holds the song's record and its start; `sequencer` and `channels` hold the rest, an
//! `impl Synth` each.

mod channels;
mod sequencer;

use super::Synth;
use super::fixed::{dbl, mul32, s16, set_dbl, udbl};
use super::voice::{self as vo, VW};
use crate::bank::Bank;

/// Words of the song record.
pub(crate) const SW: usize = 0xC28;

// The song record's words [C].
/// The song's handle (the descriptor's first word): what the end's report carries.
pub(crate) const HANDLE: usize = 0x000;
/// The voices, the mix level and the effect voices the song asks for.
pub(crate) const VOICES: usize = 0x001;
/// The tempo's scale, 16.16.
pub(crate) const TEMPO_SCALE: usize = 0x00C;
/// Added to every key of a melodic channel.
pub(crate) const TRANSPOSE: usize = 0x00F;
/// The melodic channels, a bit each (channel 10 is not).
pub(crate) const MELODIC: usize = 0x010;
/// Bit 8 paused, bit 10 ended, bit 11 a track played this slice, bit 14 General MIDI 2's banks.
pub(crate) const FLAGS: usize = 0x012;
/// The volume's fade: its rate, 16.16.
const FADE_RATE: usize = 0x014;
/// The fade's position, 16.16.
const FADE_POS: usize = 0x016;
/// The fade's bounds, its maximum first.
const FADE_MAX: usize = 0x018;
const FADE_MIN: usize = 0x019;
/// Stop at the fade's end.
const FADE_STOP: usize = 0x01A;
/// The song's volume (127 full, up to 635).
pub(crate) const SONG_VOL: usize = 0x01C;
/// The drum channel's program (< 0: its bank's own).
pub(crate) const DRUM_PROG: usize = 0x01E;
/// Loops played, and to play.
const LOOPS_DONE: usize = 0x01F;
const LOOPS: usize = 0x024;
/// The file's bank word and its length in bytes (u32).
pub(crate) const FILE: usize = 0x025;
const FILE_LEN: usize = 0x026;
/// The instruments' bank words, by remapped id.
pub(crate) const INSTR: usize = 0x028;
/// The instrument ids' remap.
pub(crate) const REMAP: usize = 0x328;
/// The channels' initial banks and programs (−1: none).
const INIT_BANK: usize = 0x628;
const INIT_PROG: usize = 0x638;
/// Registered (2) or non-registered (1) parameter numbers pending, and their numbers.
const RPN_MODE: usize = 0x648;
const RPN_LSB: usize = 0x658;
const RPN_MSB: usize = 0x668;
const NRPN_LSB: usize = 0x678;
const NRPN_MSB: usize = 0x688;
/// The channels' bank modes (0 General MIDI, 1 and 2 percussion, 3 melodic).
pub(crate) const BANK_MODE: usize = 0x698;
/// The sustain pedals.
pub(crate) const SUSTAIN: usize = 0x6A8;
/// The channels' volumes and expressions.
pub(crate) const VOLUME: usize = 0x6B8;
pub(crate) const EXPRESSION: usize = 0x6C8;
/// The pitch bends' ranges, semitones.
const BEND_RANGE: usize = 0x6D8;
/// The modulation wheels.
pub(crate) const MODW: usize = 0x6E8;
/// The bends, 1/256 semitone.
pub(crate) const BEND: usize = 0x728;
/// The programs and banks.
pub(crate) const PROGRAM: usize = 0x738;
pub(crate) const BANK: usize = 0x748;
/// Muted and solo tracks, and muted and solo channels (bit masks).
const TRACK_MUTE: usize = 0x768;
const TRACK_SOLO: usize = 0x76E;
const CH_MUTE: usize = 0x774;
const CH_SOLO: usize = 0x776;
/// µs a quarter note (u32), that over 10000 (u32), the ticks × 64 a slice (u32), the file's division.
const TEMPO: usize = 0x778;
const SPQ: usize = 0x77A;
const TPS: usize = 0x77C;
const DIVISION: usize = 0x77E;
/// The song's position: ticks × 64 and µs (u32 each; advanced per call).
const POS64: usize = 0x780;
const POS_US: usize = 0x782;
const POS_HI: usize = 0x784;
const POS_HI2: usize = 0x785;
/// The saved track state for a loop point.
const SAVE_PTR: usize = 0x786;
const SAVE_STATUS: usize = 0x88A;
/// The tracks: status (0 done, 1 to start, 2 playing), running status, length, word pointer, byte parity, start
/// word, start parity, countdown (ticks × 64, u32), ticks (u32).
const STATUS: usize = 0x8D0;
const RUNNING: usize = 0x911;
const TRACK_LEN: usize = 0x952;
const PTR: usize = 0x9D4;
const PAR: usize = 0xA15;
const START_PTR: usize = 0xA56;
const START_PAR: usize = 0xA97;
const COUNTDOWN: usize = 0xAD8;
const TICKS: usize = 0xB5A;
/// Tracks a song holds.
pub(crate) const TRACKS: usize = 0x41;
/// SP-MIDI: its mode (General MIDI 2 or a polyphony message), a channel muted for polyphony, the polyphony per
/// priority, the channels by priority.
pub(crate) const MIP: usize = 0xBDC;
pub(crate) const MIP_OVER: usize = 0xBDD;
pub(crate) const MIP_VAL: usize = 0xBDE;
pub(crate) const MIP_CH: usize = 0xBEE;
/// The channels' bank select, MSB and LSB, as the General MIDI 2 logic keeps them.
const BANK_MSB: usize = 0xBFE;
const BANK_LSB: usize = 0xC0E;
/// The bank's base addresses (u32 each, `0x200000`; the instruments' at `0xC1E`): the samples, the file and tracks.
pub(crate) const BASE_SAMPLES: usize = 0xC20;
const BASE_TRACKS: usize = 0xC22;

/// The drum channel.
const DRUMS: usize = 9;

/// A bit of a mask in the song record.
fn bit(s: &[u16], at: usize, n: usize) -> bool {
    s.get(at + (n >> 4)).is_some_and(|w| w >> (n & 15) & 1 != 0)
}

fn set_bit(s: &mut [u16], at: usize, n: usize, on: bool) {
    if let Some(w) = s.get_mut(at + (n >> 4)) {
        if on {
            *w |= 1 << (n & 15);
        } else {
            *w &= !(1 << (n & 15));
        }
    }
}

/// General MIDI's exclusive drum pairs in SP-MIDI mode (0x042AF2): a note of the first kills the channel's notes of
/// the others.
fn exclusive(note: u16) -> Option<(u16, u16)> {
    Some(match note {
        0x2E => (0x2A, 0x2C),
        0x1D => (0x1E, 0),
        0x1E => (0x1D, 0),
        0x2A => (0x2C, 0x2E),
        0x2C => (0x2A, 0x2E),
        0x47 => (0x48, 0),
        0x48 => (0x47, 0),
        0x49 => (0x4A, 0),
        0x4A => (0x49, 0),
        0x4E => (0x4F, 0),
        0x4F => (0x4E, 0),
        0x50 => (0x51, 0),
        0x51 => (0x50, 0),
        0x56 => (0x57, 0),
        0x57 => (0x56, 0),
        _ => return None,
    })
}

impl Synth {
    // ---- the song's start --------------------------------------------------------------------------------------

    /// The channels' reset (0x043CCA with `full`): `ch` −1 for all. The bank reset writes channel 0's bank alone
    /// (`S[0x748]`, not `S[0x748 + ch]`) \[C: `0x043D4A`\].
    #[cold]
    fn reset_channels(&mut self, ch: Option<usize>, full: bool) {
        let (lo, hi) = ch.map_or((0, 16), |c| (c, c + 1));
        let s = &mut self.s;
        for c in lo..hi {
            if full {
                s[PROGRAM + c] = c as u16;
                if c == DRUMS {
                    s[PROGRAM + DRUMS] = 0;
                }
                s[VOLUME + c] = 100;
                s[EXPRESSION + c] = 127;
                s[0x6F8 + c] = 0;
                s[0x708 + c] = 0;
                s[0x718 + c] = 0;
            }
            s[RPN_MODE + c] = 0;
            for o in [RPN_LSB, RPN_MSB, NRPN_LSB, NRPN_MSB] {
                s[o + c] = 0xFFFF;
            }
            s[SUSTAIN + c] = 0;
            s[BANK_MODE + c] = 0;
            s[BANK] = 0;
            s[BEND_RANGE + c] = 2;
            s[BEND + c] = 0;
            s[MODW + c] = 0;
        }
    }

    /// The song's channels, SP-MIDI's defaults and the tempo before the file is read (0x043D68).
    #[cold]
    fn song_reset(&mut self) {
        self.reset_channels(None, true);
        for c in 0..super::opaque(16) {
            let c = c & 0xF;
            let p = self.s[INIT_PROG + c];
            if p != 0xFFFF {
                self.s[PROGRAM + c] = p;
                self.s[BANK + c] = self.s[INIT_BANK + c];
            }
        }
        self.mip_reset();
        let s = &mut self.s;
        // melodic banks but the drum channel's
        s[BANK_MSB..BANK_MSB + 16].fill(0x79);
        s[BANK_MSB + DRUMS] = 0x78;
        s[BANK_LSB..BANK_LSB + 16].fill(0);
        let dp = s[DRUM_PROG];
        if dp == 0xFFFF {
            s[PROGRAM + DRUMS] = 0;
            s[BANK + DRUMS] = 0;
            s[INIT_PROG + DRUMS] = 0;
            s[INIT_BANK + DRUMS] = 0;
        } else if dp != 0 {
            s[PROGRAM + DRUMS] = dp;
        }
        if dbl(s, TEMPO_SCALE) == 0 {
            set_dbl(s, TEMPO_SCALE, 0x1_0000);
        }
        set_dbl(s, TEMPO, 500_000);
        set_dbl(s, POS_US, 0);
        set_dbl(s, POS64, 0);
        let spq = self.udiv(500_000, 10_000);
        set_dbl(&mut self.s, SPQ, spq);
        self.s[DIVISION] = 60;
        self.set_tps(60);
    }

    /// The ticks × 64 a slice (0x042577): `((division << 6) / spq) · scale >> 16`, nothing at division 0.
    #[cold]
    fn set_tps(&mut self, division: u16) {
        if division == 0 {
            return;
        }
        let spq = udbl(&self.s, SPQ);
        let tps = if spq == 0 {
            0
        } else {
            let q = self.udiv(u32::from(division) << 6, spq);
            mul32(dbl(&self.s, TEMPO_SCALE), q.cast_signed()).cast_unsigned() >> 16
        };
        set_dbl(&mut self.s, TPS, tps);
    }

    /// Four bytes at byte `off` of bank word `w`, big-endian (0x043AE7).
    #[cold]
    fn bytes4<B: Bank + ?Sized>(bank: &B, w: u32, off: u32) -> u32 {
        (0..4).fold(0u32, |a, k| a << 8 | u32::from(bank.byte(w, off + k)))
    }

    /// The file walked (0x043E53): its header found in its first bytes, its division, each track chunk's place and
    /// length. Returns the DSP's status: 2 read, 5 not.
    #[cold]
    pub(crate) fn song_start<B: Bank + ?Sized>(&mut self, bank: &B) -> u16 {
        self.song_reset();
        let file = u32::from(self.s[FILE]);
        if file == 0 {
            return 5;
        }
        let len = udbl(&self.s, FILE_LEN);
        let search = len.min(0xBB6);
        if search == 0 {
            return 5;
        }
        // the header: its "MThd" at any byte of the file's first 0xBB6 [C]
        let (mut w, mut par) = (file, 0u32);
        let mut found = false;
        for _ in 0..search {
            if Self::bytes4(bank, w, par) == 0x4D54_6864 {
                found = true;
                break;
            }
            if par == 1 {
                w += 1;
            }
            par ^= 1;
        }
        if !found {
            return 5;
        }
        let format = u16::from_be_bytes([bank.byte(w, par + 8), bank.byte(w, par + 9)]);
        let ntracks = u16::from_be_bytes([bank.byte(w, par + 10), bank.byte(w, par + 11)]);
        let division = u16::from_be_bytes([bank.byte(w, par + 12), bank.byte(w, par + 13)]);
        self.s[DIVISION] = division;
        if format >= 2 {
            return 5;
        }
        self.set_tps(division);
        // the first track chunk within the next 0xBB6 bytes
        let mut found = false;
        for _ in 0..search {
            if Self::bytes4(bank, w, par) == 0x4D54_726B {
                found = true;
                break;
            }
            if par == 1 {
                w += 1;
            }
            par ^= 1;
        }
        if !found {
            return 5;
        }
        let mut remain = len.cast_signed();
        let mut t = 0usize;
        while remain > 0 && t < TRACKS {
            if Self::bytes4(bank, w, par) != 0x4D54_726B {
                break;
            }
            let chunk_len = Self::bytes4(bank, w, par + 4);
            // the data: 8 bytes on
            let b = par + 8;
            let (dw, dpar) = (w + (b >> 1), b & 1);
            remain = remain.wrapping_sub(8);
            let base = self.s[BASE_TRACKS + 1];
            let s = &mut self.s;
            s[PTR + t] = (dw as u16).wrapping_sub(base);
            s[START_PTR + t] = (dw as u16).wrapping_sub(base);
            s[PAR + t] = dpar as u16;
            s[START_PAR + t] = dpar as u16;
            set_dbl(s, COUNTDOWN + 2 * t, 0);
            set_dbl(s, TICKS + 2 * t, 0);
            s[STATUS + t] = 1;
            set_dbl(s, TRACK_LEN + 2 * t, chunk_len);
            // past the chunk
            let e = u64::from(dpar) + u64::from(chunk_len);
            w = dw.wrapping_add((e >> 1) as u32);
            par = (e & 1) as u32;
            remain = remain.wrapping_sub(chunk_len.cast_signed());
            if remain < 0 {
                // a chunk past the file's end [C: 0x0440D8]
                t = 0;
                break;
            }
            // a chunk ends "2F 00", or with a 0, or the song must say it has no tracks [C: 0x0440DB]
            if bank.byte(w.wrapping_sub(1), par) != 0x2F {
                let back1 = if par >= 1 {
                    bank.byte(w, par - 1)
                } else {
                    bank.byte(w.wrapping_sub(1), 1)
                };
                if back1 != 0 {
                    return if ntracks == 0 { 2 } else { 5 };
                }
            }
            t += 1;
        }
        if t != usize::from(ntracks) {
            return 5;
        }
        2
    }

    /// The song registered and its masks cleared (0x044141's end): no track or channel muted or soloed, every
    /// channel melodic but channel 10.
    #[cold]
    pub(crate) fn song_register(&mut self) {
        let s = &mut self.s;
        s[FLAGS] = (s[FLAGS] | 0x0C00) & 0xFBFF;
        s[LOOPS_DONE] = 0;
        s[LOOPS] = 0;
        // the tracks' mute and solo bits (65: four words and a bit), their saved pointers, statuses and positions
        for m in [TRACK_MUTE, TRACK_SOLO] {
            s[m..m + TRACKS / 16].fill(0);
            set_bit(s, m, TRACKS - 1, false);
        }
        s[SAVE_PTR..SAVE_PTR + TRACKS].fill(0);
        s[SAVE_STATUS..SAVE_STATUS + TRACKS].fill(0);
        s[0x808..0x808 + 2 * TRACKS].fill(0);
        s[POS_HI] = 0;
        s[POS_HI2] = 0xFFFF;
        // every channel unmuted, none soloed, melodic but the drum channel
        s[CH_MUTE] = 0;
        s[CH_SOLO] = 0;
        s[MELODIC] = 0xFFFF;
        set_bit(s, MELODIC, DRUMS, false);
        s[FLAGS] |= 0x0180;
        self.g.song = true;
        self.g.active = true;
    }
}

/// The voice record's length, for the song's checks.
const _: () = assert!(VW == 0x288);
