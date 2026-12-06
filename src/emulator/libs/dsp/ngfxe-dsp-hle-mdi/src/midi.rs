// SPDX-License-Identifier: MPL-2.0

//! The DSP's MIDI synthesiser as the MIDI player sees it (resource `0xE9`): the player's dialogue — open, load, play,
//! stop, pause, resume, close — over [`crate::synth`], the DSP's own synthesiser, whose slices sound through the
//! mixer's `dsp`-MIDI source.
//!
//! **What the MCU does** [C, 04.08; the same on 06.34 and RM-37 03.10]: it reads the tune's Standard MIDI File and,
//! holding the DSP's memory bank (DSPMIF `+0x04` bit 8 cleared, `0x0138A5AA`), writes it verbatim into the bank it
//! shares with the DSP ([`crate::bank`]), then the instruments' samples and a song descriptor (`0x0138A888`); it gives
//! the bank back and asks the DSP. `E9/04` carries the descriptor's DSP address; the descriptor is the song's record,
//! `0xC26` words, the file's DSP address at `+0x4A` and its length at `+0x4C` (`0x0138A944..0x0138A954`) \[C\].
//!
//! **What the model does** (a golden move): the DSP's synthesiser renders a slice of 160 samples at 16 kHz at each
//! slice's time (every 10 ms from the play's answer), reading the song, its instruments and their samples from the
//! shared bank (the bank-peek back door), and the slice sounds in the mixer one slice later (the DSP's output ring, one
//! slice deep **\[S\]**). Every sample is the DSP's \[C:run\]. A slice reports the light and vibra channel's notes
//! (`E9/17`) and SP-MIDI's polyphony overflow (`E9/18`). The song's end (`E9/14 [handle][checksum]`) is reported at the
//! next slice's time once its tracks are done, or for a stop at the stop's answer, after it, as the DSP's next dispatch
//! of the synthesiser does (LLE mode) \[C:run\]. Nothing more is rendered after it, so a stopped song's released
//! voices are never heard, as on the DSP.

use ngfxe_dsp::ports::{McuPeek, VoicePort};
use ngfxe_emu_state::Visitor;

use crate::audio::{AudioServer, SLICE};
use crate::bank::BankView;
use crate::synth::{Report, Slice, Synth};

/// Voices the open may ask for.
pub const VOICES: u8 = 16;
/// The DSP's output ring: a slice sounds this long after its time **\[S\]**.
pub const LATENCY_MS: u64 = 10;

/// What the synthesiser reports to the player, each at its tick.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Event {
    /// `E9/14`: the song has ended, `[handle][checksum]`.
    Ended(u64, [u8; 6]),
    /// `E9/17`: the light and vibra channel's note.
    Light(u64, [u8; 4]),
    /// `E9/18`: SP-MIDI's polyphony overflow.
    Polyphony(u64, [u8; 2]),
}

/// The synthesiser the player drives.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Midi {
    /// A song is loaded.
    pub loaded: bool,
    /// It plays.
    pub playing: bool,
    /// Voices the open asked for (1..=16).
    pub poly: u8,
    /// The machine clock, the HLE's (given at the open): a fact of the saved state, as the HLE's own is.
    pub machine_hz: u64,
    /// The DSP's synthesiser.
    pub synth: Synth,
    /// Machine tick of the first slice.
    pub t0: u64,
    /// The next slice's index.
    pub k: u64,
    /// Machine tick of the song's end report, once known.
    pub end_at: u64,
    /// Songs refused.
    pub bad: u32,
}

impl Midi {
    /// A synthesiser opened (`E9/00 [rate][voices][mix level]`, 0x043C07) on a machine of `machine_hz`, not 0 (the
    /// HLE's clock, resolved once: [`crate::HleDsp::new`]): `poly` clamped to 1..=16.
    #[must_use]
    pub fn open(rate: u16, poly: u8, mix: u16, machine_hz: u64) -> Midi {
        let poly = poly.clamp(1, VOICES);
        Midi {
            loaded: false,
            playing: false,
            poly,
            machine_hz,
            synth: Synth::open(rate, u16::from(poly), mix),
            t0: 0,
            k: 0,
            end_at: 0,
            bad: 0,
        }
    }

    /// The song the descriptor at DSP word `desc` names (`E9/04`, 0x0465C1): false when the bank cannot be read.
    pub fn load<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>, desc: u32) -> bool {
        self.playing = false;
        let ok = bank.is_some() && self.synth.load(&BankView(bank), desc);
        if !ok {
            self.bad = self.bad.wrapping_add(1);
        }
        self.loaded = ok;
        ok
    }

    /// Plays the loaded song, its first slice at machine tick `at` (`E9/06`, 0x046637): false when its file is not
    /// one the DSP plays.
    pub fn play<B: McuPeek + ?Sized>(&mut self, bank: Option<&B>, at: u64) -> bool {
        if !self.loaded || !self.synth.play(&BankView(bank)) {
            self.bad = self.bad.wrapping_add(1);
            return false;
        }
        self.t0 = at;
        self.k = 0;
        self.end_at = at;
        self.playing = true;
        true
    }

    /// Stop (`E9/08`), answered at machine tick `answer`: the song ends there, no slice is rendered after the ones due
    /// before it, and [`Midi::service`] reports the end (`E9/14 [handle][checksum]`) at `answer`. The DSP's next
    /// dispatch of the synthesiser, right after its answer, sees the stop and reports the end (LLE mode: 22–65 µs after
    /// the answer, phase 0 at 0x046C68, no slice between) \[C:run\].
    pub fn stop(&mut self, answer: u64) {
        if self.playing {
            self.synth.stop();
            self.end_at = answer;
        }
    }

    /// Pause (`E9/0A`) and resume (`E9/0C`).
    pub fn pause(&mut self) {
        if self.playing {
            self.synth.pause();
        }
    }

    /// See [`Midi::pause`].
    pub fn resume(&mut self) {
        if self.playing {
            self.synth.resume();
        }
    }

    /// The synthesiser closed (`E9/12`): nothing more is rendered or reported.
    pub fn close(&mut self) {
        self.playing = false;
        self.loaded = false;
    }

    /// Machine tick of slice `k`.
    fn slice_at(&self, k: u64) -> u64 {
        self.t0.wrapping_add(k.wrapping_mul(self.machine_hz) / 100)
    }

    /// Renders every slice whose time has come by `now`, each into the mixer on source `src` one slice later, and
    /// passes what the slices report to `report`. A slice goes through the DSP's sound after the synthesiser (`server`:
    /// family A's audio server's stages, a slice later still, and v4's music path) when its layout is known; `tone`
    /// says whether a tone sounds.
    #[allow(
        clippy::too_many_arguments,
        reason = "the HLE's tick's lend: the bank, the voices and their source, the time, the reports, the sound after"
    )]
    pub fn service<B: McuPeek + ?Sized, X: VoicePort + ?Sized>(
        &mut self,
        bank: Option<&B>,
        mut voices: Option<&mut X>,
        src: u32,
        now: u64,
        report: &mut dyn FnMut(Event),
        server: &mut AudioServer,
        tone: bool,
    ) {
        let view = BankView(bank);
        let latency = LATENCY_MS.wrapping_mul(self.machine_hz) / 1000;
        let rate = if self.synth.g.rate == 3 { 16_000 } else { 8000 };
        while self.playing {
            // a stopped song's end at the stop's answer; else the next slice
            let t = if self.synth.stopping {
                self.end_at
            } else {
                self.slice_at(self.k)
            };
            if t > now {
                break;
            }
            match self.synth.slice(&view) {
                Slice::Sound(pcm, reports) => {
                    let n = usize::from(self.synth.g.slice).min(pcm.len());
                    // at 16 kHz the DSP's sound after its synthesiser; at 8 kHz (no song measured) the slice as it is
                    let out = if rate == 16_000 && n == SLICE {
                        server.slice(bank, &pcm[..n], tone).map(|o| {
                            #[cfg(feature = "trial")]
                            server.record(t.wrapping_add(latency), &o);
                            o.pcm
                        })
                    } else {
                        let mut w = [0i16; SLICE];
                        w[..n].copy_from_slice(&pcm[..n]);
                        Some(w)
                    };
                    if let (Some(v), Some(o)) = (voices.as_deref_mut(), out) {
                        v.pcm(src, t.wrapping_add(latency), rate, &o[..n]);
                    }
                    for r in reports.into_iter().flatten() {
                        report(match r {
                            Report::Light(p) => Event::Light(t, p),
                            Report::Polyphony(p) => Event::Polyphony(t, p),
                        });
                    }
                    self.k = self.k.wrapping_add(1);
                }
                Slice::End(p) => {
                    self.playing = false;
                    self.end_at = t;
                    // the slice family A's audio server holds back sounds after the song's end or its stop
                    if let Some(o) = server.flush(bank, tone) {
                        #[cfg(feature = "trial")]
                        server.record(t.wrapping_add(latency), &o);
                        if let Some(v) = voices.as_deref_mut() {
                            v.pcm(src, t.wrapping_add(latency), rate, &o.pcm);
                        }
                    }
                    report(Event::Ended(t, p));
                }
            }
        }
    }

    /// The synthesiser's state, inside the DSP's section: the dialogue's, then the synthesiser's own. The machine clock
    /// is a fact: a load holds the file's to this machine's and refuses another (MISMATCH).
    pub fn visit_state(&mut self, v: &mut dyn Visitor) {
        v.field("m->loaded");
        v.bool(&mut self.loaded);
        v.field("m->playing");
        v.bool(&mut self.playing);
        v.field("m->poly");
        v.u8(&mut self.poly);
        v.field("m->machine_hz");
        v.fact(self.machine_hz, "the machine clock");
        v.field("m->t0");
        v.u64(&mut self.t0);
        v.field("m->k");
        v.u64(&mut self.k);
        v.field("m->end_at");
        v.u64(&mut self.end_at);
        v.field("m->bad");
        v.u32(&mut self.bad);
        self.synth.visit_state(v);
    }
}

impl ngfxe_emu_state::Visit for Midi {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.visit_state(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_clamps_the_polyphony() {
        assert_eq!(Midi::open(3, 0, 4, 26_000_000).poly, 1);
        assert_eq!(Midi::open(3, 40, 4, 26_000_000).poly, 16);
    }

    /// The clock is a fact of the saved synthesiser: one opened on another clock refuses it in the fact's words and
    /// keeps its own; one on the same clock takes it whole.
    #[test]
    fn a_synthesiser_of_another_clock_is_refused() {
        let mut saved = Midi::open(3, 16, 10, 26_000_000);
        let bytes = ngfxe_emu_state::save("dsp", &mut saved).unwrap();

        let mut other = Midi::open(3, 16, 10, 13_000_000);
        let e = ngfxe_emu_state::load("dsp", &mut other, &bytes).unwrap_err();
        assert_eq!(e.code, ngfxe_emu_core::ResultCode::ErrMismatch);
        assert_eq!(
            e.why,
            "dsp: the machine clock is 26000000 (0x18CBA80) in the snapshot and 13000000 (0xC65D40) in this machine"
        );
        assert_eq!(other.machine_hz, 13_000_000);

        let mut same = Midi::open(0, 4, 4, 26_000_000);
        ngfxe_emu_state::load("dsp", &mut same, &bytes).unwrap();
        assert_eq!(same, saved);
    }
}
