// SPDX-License-Identifier: MPL-2.0

//! The DSP's MIDI synthesiser as its code runs it, slice by slice — the model behind [`crate::midi`].
//!
//! **What the DSP runs** \[C:fw\]: Beatnik's miniBAE, ported by Nokia — its tables word for word, its voice,
//! envelope, LFO and instrument layouts, its 20.12 stepping — on the phone's own bank (the MCU writes the song's
//! descriptor, the file, the instruments and their 16-bit samples into the bank it shares with the DSP). Nokia's port
//! renders 160 samples a slice at 16 kHz, times the envelopes and LFOs at 9548 µs a slice and the sequencer at
//! 10 000 µs, mixes the voices into 32 bits, takes `mix >> 9` saturated, and — on the four-voice builds (RM-37) —
//! runs that through a 490 Hz high-pass and a soft limiter; it keeps a running checksum of what it rendered and
//! reports it with the song's end.
//!
//! **The model** runs those slices on the same words the DSP keeps — its song record, its voice records, its lists,
//! read from the same bank through the bank-peek back door — so that every sample is the DSP's: checked against LLE
//! mode on the six builds, the start-up tune and the Gallery's first tone end with the checksum the DSP reports
//! \[C:run\].
//!
//! **Not modelled**: the DSP's scheduling (on RH-20 in LLE mode it renders slower than the codec takes the slices); HLE
//! mode renders at the slices' own times.
//!
//! **Its size** (the web module's budget): the model's routines are `#[cold]` — optimised for size, not speed, whatever
//! their frequency (a 16-voice song of 30 s renders in about 50 ms natively) — but the per-sample fetch (the voice
//! module's cursor); the bank's word read, the sample window's fill and the C runtime's divisions stay out of line; the
//! song record and the voices are fixed-size arrays indexed through masks the compiler can see (no bounds panics).

mod fixed;
#[cfg(any(test, feature = "fixture"))]
pub mod fixture;
mod lists;
mod song;
mod tables;
mod voice;

use alloc::boxed::Box;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::Visitor;

// the slice the synthesiser renders at 16 kHz is the one the audio server's stages and v4 take
use crate::audio::SLICE;
use crate::bank::{Bank, shm_mcu};
use crate::c55x::{hi16, hi17, rnd, sat32};
use fixed::{div32, norm_ac3, norm_ac3_u, set_dbl};
use lists::Lists;
use song::SW;
use voice::{VW, Voice};

/// `n` hidden from the optimiser: a loop to it (the channels, an envelope's stages, a division's bits) stays a loop
/// instead of `n` copies of its body — the web module's size; what it indexes is masked. The loops are once a
/// slice or rarer.
pub(crate) fn opaque(n: usize) -> usize {
    core::hint::black_box(n)
}
/// µs an envelope or an LFO advances a slice \[C: `0x0448C8`\].
const SLICE_US: i32 = 9548;

/// The synthesiser's globals (the DSP's `G`).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) struct Globals {
    /// The rate code (3: 16 kHz).
    pub(crate) rate: u32,
    /// The master volume's scale: `4096 / mix level` (×100 past the build's voices) \[C: `0x0448E6`\].
    pub(crate) scale: i32,
    /// Voices, mix level, effect voices.
    pub(crate) voices: u16,
    pub(crate) mix_level: u16,
    pub(crate) fx: u16,
    /// Samples a slice.
    pub(crate) slice: u16,
    /// The start stamps' serial within a slice.
    pub(crate) serial: u32,
    /// Slices since the play.
    pub(crate) slices: u32,
    /// The output's checksum.
    pub(crate) checksum: u32,
    /// A song is registered; it plays.
    pub(crate) song: bool,
    pub(crate) active: bool,
    /// Its tracks have all ended.
    pub(crate) ended: bool,
    /// The voices' lists.
    pub(crate) lists: Lists,
    /// The light and vibra channel (`0x10`: none), its key in bits 8–14.
    pub(crate) watch: u16,
    /// Its state: bit 9 a note on to report, bit 8 reported, the velocity below.
    pub(crate) watch_state: u16,
}

/// What a slice asks of the player besides its sound.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Report {
    /// `E9/17`: the light and vibra channel's note, `[velocity (0 off)][pitch / 250]`.
    Light([u8; 4]),
    /// `E9/18`: SP-MIDI's polyphony message muted the song's first channel, `[handle]`.
    Polyphony([u8; 2]),
}

/// A slice's outcome.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "a slice's samples, returned by value once a slice"
)]
pub enum Slice {
    /// Its samples, and what it reports (the polyphony at its start, the light at its end).
    Sound([i16; SLICE], [Option<Report>; 2]),
    /// The song has ended or was stopped: `E9/14 [handle][checksum]`; nothing more is rendered.
    End([u8; 6]),
}

/// The song record, [`SW`] words.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Record(Box<[u16; SW]>);

impl Record {
    fn new() -> Record {
        Record(Box::new([0; SW]))
    }
}

impl core::ops::Deref for Record {
    type Target = [u16];
    fn deref(&self) -> &[u16] {
        &self.0[..]
    }
}

impl core::ops::DerefMut for Record {
    fn deref_mut(&mut self) -> &mut [u16] {
        &mut self.0[..]
    }
}

/// The synthesiser: the globals, the song record, the voice records.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Synth {
    /// The build's voices: the open's polyphony \[S\] — the lists' code is compiled for it (4 on RM-37, 16 on RH-20).
    pub(crate) max_voices: u16,
    pub(crate) g: Globals,
    /// The song record (the descriptor's words and the DSP's own).
    pub(crate) s: Record,
    /// The voice records: the build's (`max_voices`) first, the rest never used.
    pub(crate) v: Box<[Voice; 16]>,
    /// AC3's low word as the last division left it (`fixed::norm_ac3`).
    pub(crate) ac3: u16,
    /// The four-voice builds' output stage: the high-pass and the limiter \[S: RM-37's code runs it on every slice;
    /// RH-20's leaves it to the audio server's settings\].
    pub(crate) high_pass: bool,
    /// The high-pass's state.
    pub(crate) hp_z: [i16; 2],
    /// Stopped: the next dispatch ends the song (the DSP's `0xA9FC`).
    pub(crate) stopping: bool,
    /// The polyphony report is still to send (the DSP's `0xA9F4`).
    pub(crate) mip_notice: bool,
}

impl Synth {
    /// A synthesiser opened for `voices` at `rate` with `mix_level` (0x043C07, `E9/00`).
    #[must_use]
    #[cold]
    pub fn open(rate: u16, voices: u16, mix_level: u16) -> Synth {
        let n = voices.clamp(1, 16);
        let mut sy = Synth {
            max_voices: n,
            g: Globals::default(),
            s: Record::new(),
            v: voice_records(),
            ac3: 0,
            high_pass: n <= 4,
            hp_z: [0; 2],
            stopping: false,
            mip_notice: false,
        };
        sy.g.rate = u32::from(rate);
        sy.g.slice = if rate == 3 { 160 } else { 80 };
        sy.g.watch = 0x10;
        sy.mixer(n, mix_level, 0);
        sy
    }

    /// The voices and the mix level (0x043B98, 0x0448E6): the master scale from them.
    #[cold]
    fn mixer(&mut self, voices: u16, mix: u16, fx: u16) {
        self.g.voices = voices.min(self.max_voices);
        self.g.mix_level = mix;
        self.g.fx = fx;
        let n = i32::from(self.g.fx) + i32::from(self.g.voices);
        let a = n.wrapping_shl(12);
        let m = i32::from(mix).wrapping_shl(4);
        let a = if mix > self.max_voices {
            self.sdiv(a.wrapping_mul(100), m).wrapping_mul(0x100)
        } else {
            self.sdiv(a, m).wrapping_mul(0x100)
        };
        let a = (a >> 8).wrapping_shl(8);
        self.g.scale = self.sdiv(a, n.wrapping_shl(4));
    }

    /// An unsigned division through the C runtime's helper: the quotient, AC3 as it leaves it.
    #[inline(never)]
    pub(crate) fn udiv(&mut self, a: u32, b: u32) -> u32 {
        if let Some(x) = norm_ac3_u(a, b) {
            self.ac3 = x;
        }
        match a.checked_div(b) {
            Some(q) => q,
            None if a == 0 => 0,
            None => u32::MAX,
        }
    }

    /// A signed division through the C runtime's helper.
    #[inline(never)]
    pub(crate) fn sdiv(&mut self, a: i32, b: i32) -> i32 {
        if let Some(x) = norm_ac3(a, b) {
            self.ac3 = x;
        }
        if b == 0 {
            return if a > 0 {
                i32::MAX
            } else if a < 0 {
                i32::MIN
            } else {
                0
            };
        }
        div32(a, b)
    }

    /// The voices served: the song's, at most the build's (and 16).
    pub(crate) fn nv(&self) -> usize {
        usize::from(self.g.voices.min(self.max_voices)).min(16)
    }

    /// A voice's start stamp's base: `10000 · (slices + 1)` (0x042276).
    fn stamp_base(&self) -> u32 {
        self.g.slices.wrapping_mul(10_000).wrapping_add(10_000)
    }

    /// The song the descriptor at bank word `desc` names, loaded (`E9/04`, phase 11: 0x0465C1): its record copied,
    /// the bank's bases set, its voices and mix level taken. False when the bank cannot be read.
    #[cold]
    pub(crate) fn load<B: Bank + ?Sized>(&mut self, bank: &B, desc: u32) -> bool {
        if shm_mcu(desc) == 0 {
            return false;
        }
        // the synthesiser opened again (0x04655F → 0x043C07): every voice free, the lists empty, no song
        for vi in 0..opaque(16) {
            self.v[vi & 0xF][voice::MODE] = 0;
        }
        self.g.lists = Lists::default();
        self.g.song = false;
        self.s.fill(0);
        for (k, chunk) in self.s[..0xC26].chunks_mut(256).enumerate() {
            bank.words(desc.wrapping_add(256 * k as u32), chunk);
        }
        for o in [0xC1E, 0xC20, 0xC22] {
            set_dbl(&mut self.s, o, 0x0020_0000);
        }
        let (v, m, f) = (self.s[song::VOICES], self.s[song::VOICES + 1], self.s[song::VOICES + 2]);
        if v != self.g.voices || m != self.g.mix_level || f != self.g.fx {
            self.mixer(v, m, f);
        }
        self.stopping = false;
        self.mip_notice = true;
        true
    }

    /// The loaded song started (`E9/06`, phase 12: 0x046637, 0x044141; phases 8–10): its file walked, the song
    /// registered, the slice count and the checksum reset. False when the file is not one the DSP plays.
    #[cold]
    pub(crate) fn play<B: Bank + ?Sized>(&mut self, bank: &B) -> bool {
        self.release_all(true);
        if self.song_start(bank) != 2 {
            return false;
        }
        self.song_register();
        self.s[song::FLAGS] &= 0xFE7F;
        self.g.slices = 0;
        self.g.ended = false;
        self.g.lists.ready = false;
        self.g.watch = 0x10;
        self.g.watch_state = 0;
        self.g.checksum = 0;
        self.hp_z = [0; 2];
        self.stopping = false;
        true
    }

    /// Stop (`E9/08`, 0x046517 → 0x044497): paused, every voice released, the tracks stopped; the synthesiser's next
    /// dispatch ends the song (phase 0) — right after the stop's answer \[C:run\] — and renders nothing more: the
    /// releases are never heard \[C\].
    pub(crate) fn stop(&mut self) {
        self.pause();
        self.song_stop_tracks(false);
        self.stopping = true;
    }

    /// Pause (`E9/0A`, 0x0444C1): the sequencer holds, every voice is released (their tails still sound).
    pub(crate) fn pause(&mut self) {
        if self.s[song::FLAGS] & 0x0100 == 0 {
            self.s[song::FLAGS] |= 0x0100;
            self.release_all(false);
        }
    }

    /// Resume (`E9/0C`, 0x0444DF).
    pub(crate) fn resume(&mut self) {
        if self.s[song::FLAGS] & 0x0100 != 0 {
            self.s[song::FLAGS] &= 0xFE7F;
        }
    }

    /// One slice (the phases 0–7 of 0x046C68) \[C\].
    #[cold]
    pub(crate) fn slice<B: Bank + ?Sized>(&mut self, bank: &B) -> Slice {
        // phase 0: the song's end, the polyphony report
        if self.stopping || self.s[song::FLAGS] & 0x0400 != 0 || !self.g.song {
            return Slice::End(self.end_report());
        }
        let mut reports = [None, None];
        if self.s[song::MIP_OVER] != 0 && self.mip_notice {
            self.mip_notice = false;
            reports[0] = Some(Report::Polyphony(self.s[song::HANDLE].to_be_bytes()));
        }
        self.g.serial = 0;
        // phases 2 and 3: the voices, in their order, into the slice's mix (32 bits a sample)
        let mut mix = [0i32; SLICE];
        for vi in 0..self.nv() {
            if self.v[vi][voice::MODE] != 0 {
                self.serve(bank, vi, &mut mix);
            }
        }
        // phase 4: the sequencer
        if self.g.active {
            self.sequencer(bank);
        }
        // phase 5: the mix out, and the checksum from the third slice on
        let n = usize::from(self.g.slice).min(SLICE);
        let mut out = [0i16; SLICE];
        for (o, &m) in out.iter_mut().zip(&mix[..n]) {
            *o = (m >> 9).clamp(-32768, 32767) as i16;
        }
        if self.g.slices >= 2 {
            let sum = out[..n]
                .iter()
                .fold(0u32, |a, &x| a.wrapping_add(i32::from(x).cast_unsigned()));
            let b = (sum & 0xFF) + ((sum >> 8) & 0xFF) + ((sum >> 16) & 0xFF);
            self.g.checksum = self.g.checksum.wrapping_add(b);
        }
        // phase 7: the output stage, the light and vibra report
        if self.high_pass {
            self.output_stage(&mut out[..n]);
        }
        reports[1] = self.light();
        self.g.slices = self.g.slices.wrapping_add(1);
        Slice::Sound(out, reports)
    }

    /// The light and vibra channel's report (phase 7, 0x046E36).
    #[cold]
    fn light(&mut self) -> Option<Report> {
        let st = self.g.watch_state & 0x300;
        let ch = usize::from(self.g.watch & 0xFF);
        let post = match st {
            0x100 => self.s.get(song::SUSTAIN + ch).is_none_or(|&x| x != 1),
            0x200 => true,
            _ => false,
        };
        if !post {
            return None;
        }
        let vel = if self.g.watch_state & 0x200 != 0 {
            self.g.watch_state & 0x7F
        } else {
            0
        };
        let key = usize::from((self.g.watch >> 8) & 0x7F);
        let p = tables::pitch(key + 24);
        let w1 = self.udiv(p, 250) as u16;
        let ws = self.g.watch_state & 0xFEFF;
        self.g.watch_state = ws | ((ws >> 1) & 0x100);
        let (a, b) = (vel.to_be_bytes(), w1.to_be_bytes());
        Some(Report::Light([a[0], a[1], b[0], b[1]]))
    }

    /// RM-37's output stage (0x0478DC): a biquad high-pass, then the soft limiter \[C\].
    #[cold]
    fn output_stage(&mut self, x: &mut [i16]) {
        const C: [i64; 5] = [0xCFD2, 0x578D, 0x5413, 0xA826, 0x5413];
        let [mut z1, mut z2] = [i64::from(self.hp_z[0]), i64::from(self.hp_z[1])];
        for s in x.iter_mut() {
            let mut w = i64::from(*s) << 11;
            w += 2 * z1 * C[0];
            w -= 2 * z2 * C[1];
            let mut y = 2 * C[2] * hi17(w);
            y -= 2 * z1 * C[3];
            y += 2 * z2 * C[4];
            let out = hi16(rnd(sat32(y << 5)));
            z2 = z1;
            z1 = i64::from(hi16(rnd(sat32(w))));
            *s = limit(out);
        }
        self.hp_z = [z1 as i16, z2 as i16];
    }

    /// The song's end as phase 0 reports it (`E9/14`, 0x046D28): `[handle][checksum]`.
    pub(crate) fn end_report(&self) -> [u8; 6] {
        let h = self.s[song::HANDLE].to_be_bytes();
        let c = self.g.checksum.to_be_bytes();
        [h[0], h[1], c[0], c[1], c[2], c[3]]
    }

    /// The output's running checksum.
    #[must_use]
    pub fn checksum(&self) -> u32 {
        self.g.checksum
    }

    /// The song's handle.
    #[must_use]
    pub fn handle(&self) -> u16 {
        self.s[song::HANDLE]
    }

    /// The notes the last slice started, `(channel, key)`: the voices whose stamp is that slice's.
    pub fn notes_of_last_slice(&self) -> impl Iterator<Item = (u8, u8)> + '_ {
        self.v
            .iter()
            .filter(move |w| w[voice::MODE] != 0 && fixed::udbl(&w[..], voice::STAMP) / 10_000 == self.g.slices)
            .map(|w| (w[voice::CH] as u8, w[voice::KEY] as u8))
    }

    /// Voices sounding.
    #[must_use]
    pub fn sounding(&self) -> usize {
        self.v.iter().filter(|w| w[voice::MODE] != 0).count()
    }

    /// The model's state: the globals, the song record, the voices.
    pub fn visit_state(&mut self, v: &mut dyn Visitor) {
        v.field("sy->max_voices");
        v.u16(&mut self.max_voices);
        let g = &mut self.g;
        v.field("g->rate");
        v.u32(&mut g.rate);
        v.field("g->scale");
        v.i32(&mut g.scale);
        v.field("g->voices");
        v.u16(&mut g.voices);
        v.field("g->mix_level");
        v.u16(&mut g.mix_level);
        v.field("g->fx");
        v.u16(&mut g.fx);
        v.field("g->slice");
        v.u16(&mut g.slice);
        v.field("g->serial");
        v.u32(&mut g.serial);
        v.field("g->slices");
        v.u32(&mut g.slices);
        v.field("g->checksum");
        v.u32(&mut g.checksum);
        v.field("g->song");
        v.bool(&mut g.song);
        v.field("g->active");
        v.bool(&mut g.active);
        v.field("g->ended");
        v.bool(&mut g.ended);
        v.field("g->watch");
        v.u16(&mut g.watch);
        v.field("g->watch_state");
        v.u16(&mut g.watch_state);
        let l = &mut g.lists;
        v.field("l->count");
        v.u16(&mut l.count);
        // the links as bytes, a null one 0xFF (any byte past the nodes loads as null)
        let mut links = [lists::NIL; 3 + 32];
        links[..3].copy_from_slice(&[l.free, l.head, l.tail]);
        links[3..19].copy_from_slice(&l.next_free);
        links[19..].copy_from_slice(&l.next_active);
        v.field("l->links");
        v.bytes(&mut links);
        for b in links.iter_mut().take(opaque(35)) {
            if *b >= 16 {
                *b = lists::NIL;
            }
        }
        [l.free, l.head, l.tail] = [links[0], links[1], links[2]];
        l.next_free.copy_from_slice(&links[3..19]);
        l.next_active.copy_from_slice(&links[19..]);
        v.field("l->index");
        v.u16s(&mut l.index);
        v.field("l->ready");
        v.bool(&mut l.ready);
        v.field("sy->s");
        v.u16s(&mut self.s);
        let mut n = self.max_voices;
        v.field("sy->voices");
        v.u16(&mut n);
        if v.loading() {
            if n > 16 || n != self.max_voices {
                let why = alloc::format!(
                    "section {}: the synthesiser has {n} voice records for {} voices (at most 16)",
                    v.section(),
                    self.max_voices
                );
                v.fail(ResultCode::ErrFormat, why);
                return;
            }
            self.v.as_flattened_mut().fill(0);
        }
        for w in self.v.iter_mut().take(usize::from(n)) {
            v.field("sy->voice");
            v.u16s(w);
        }
        v.field("sy->ac3");
        v.u16(&mut self.ac3);
        v.field("sy->high_pass");
        v.bool(&mut self.high_pass);
        let mut z = [self.hp_z[0].cast_unsigned(), self.hp_z[1].cast_unsigned()];
        v.field("sy->hp_z");
        v.u16s(&mut z);
        self.hp_z = [z[0].cast_signed(), z[1].cast_signed()];
        v.field("sy->stopping");
        v.bool(&mut self.stopping);
        v.field("sy->mip_notice");
        v.bool(&mut self.mip_notice);
    }
}

/// Sixteen voice records, zero, built on the heap (never a 20 KiB array on a stack: `clippy::large_stack_arrays`).
fn voice_records() -> Box<[Voice; 16]> {
    let b: Box<[Voice]> = alloc::vec![[0; VW]; 16].into_boxed_slice();
    match b.try_into() {
        Ok(a) => a,
        Err(_) => unreachable!("the vector holds 16 records"),
    }
}

/// RM-37's soft limiter (0x04794A) \[C\]: up to `0x2000` in magnitude a sample passes; past it,
/// `0x4000 + 0x4BD9 · ((|x| − 0x7FFF) / 32768)³` in Q15, rounded at each product, the sign kept.
fn limit(x: i16) -> i16 {
    let a = i64::from(x).abs();
    if a <= 0x2000 {
        return x;
    }
    let h = a - 0x7FFF;
    let sq = (2 * h * h + 0x8000) >> 16;
    let cu = (2 * sq * h + 0x8000) >> 16;
    let y = ((0x4000i64 << 16) + 2 * cu * 0x4BD9 + 0x8000) >> 16;
    (if x < 0 { -y } else { y }) as u16 as i16
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// The fixture's bank as the DSP reads it.
    struct Mem(Vec<u8>);

    impl Bank for Mem {
        fn word(&self, w: u32) -> u16 {
            let a = shm_mcu(w & 0xFFFF);
            if a == 0 {
                return 0;
            }
            let o = (a - 0x000C_0000) as usize;
            u16::from_be_bytes([self.0[o], self.0[o + 1]])
        }
    }

    /// The fixture's song on a synthesiser of `voices`, loaded and started.
    fn started(voices: u16) -> (Synth, Mem) {
        let (bytes, desc) = fixture::bank(voices, 10);
        let bank = Mem(bytes);
        let mut sy = Synth::open(3, voices, 10);
        assert!(sy.load(&bank, desc));
        assert!(sy.play(&bank));
        (sy, bank)
    }

    /// Slices until the end: their count, the end's payload.
    fn to_the_end(sy: &mut Synth, bank: &Mem) -> (u32, [u8; 6]) {
        for k in 0..1000 {
            if let Slice::End(p) = sy.slice(bank) {
                return (k, p);
            }
        }
        panic!("no end");
    }

    #[test]
    fn a_song_ends_at_the_slice_after_its_last() {
        let (mut sy, bank) = started(16);
        let (n, p) = to_the_end(&mut sy, &bank);
        // 0.75 s of song: its tracks end in slice 76, the next slice ends it — the handle, the checksum
        assert_eq!(n, 77);
        assert_eq!(p, [0x00, 0x01, 0x00, 0x00, 0x68, 0xDC]);
        assert_eq!(sy.checksum(), 0x68DC);
    }

    #[test]
    fn a_stopped_songs_releases_are_never_rendered() {
        let (mut sy, bank) = started(16);
        for _ in 0..30 {
            assert!(matches!(sy.slice(&bank), Slice::Sound(..)));
        }
        let sum = sy.checksum();
        assert_eq!(sy.sounding(), 1, "A4");
        sy.stop();
        assert_eq!(
            sy.slice(&bank),
            Slice::End([
                0x00,
                0x01,
                (sum >> 24) as u8,
                (sum >> 16) as u8,
                (sum >> 8) as u8,
                sum as u8
            ])
        );
    }

    #[test]
    fn a_paused_song_holds_and_its_voices_release() {
        let (mut sy, bank) = started(16);
        for _ in 0..30 {
            let _ = sy.slice(&bank);
        }
        sy.pause();
        // the release (50 ms, the instrument's) sounds out; the sequencer holds: no end however long
        let mut last = 0;
        for k in 0..200 {
            match sy.slice(&bank) {
                Slice::Sound(pcm, _) => {
                    if pcm.iter().any(|&x| x != 0) {
                        last = k;
                    }
                }
                Slice::End(_) => panic!("a paused song ended"),
            }
        }
        assert!((4..=7).contains(&last), "the release, 50 ms: {last}");
        assert_eq!(sy.sounding(), 0);
        sy.resume();
        let (n, _) = to_the_end(&mut sy, &bank);
        assert!((45..=48).contains(&n), "the song's 0.47 s left: {n} slices");
    }

    #[test]
    fn the_limiter_is_the_dsps() {
        assert_eq!(limit(0x2000), 0x2000);
        assert_eq!(limit(-0x2000), -0x2000);
        assert_eq!(limit(13_158), 12_223);
        assert_eq!(limit(-13_158), -12_223);
        assert_eq!(limit(i16::MAX), 0x4000);
        assert_eq!(limit(i16::MIN), -0x4000);
    }

    #[test]
    fn four_voices_run_the_output_stage() {
        let (mut sy, bank) = started(4);
        assert!(sy.high_pass);
        assert!(!started(16).0.high_pass);
        // a step: the high-pass lets its edge through and falls back towards 0
        let mut x = [8000i16; SLICE];
        sy.output_stage(&mut x);
        assert!(x[0] > 4000, "{}", x[0]);
        assert!(x[SLICE - 1].abs() < x[0] / 4, "{} {}", x[0], x[SLICE - 1]);
        let _ = bank;
    }
}
