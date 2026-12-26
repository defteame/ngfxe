// SPDX-License-Identifier: MPL-2.0

//! The UIF's codec interface in LLE mode: the audio words between the companion's codec and the Lead3. The DSP reads
//! the microphone's words from `UIFCTDB` (`+0x36`, DSP port `0x821B`) and writes the earpiece's to `UIFCRDB` (`+0x38`,
//! port `0x821C`), in frames that `HW_AudioInt` (`0x423`, CTSI IIDR5 bit 5, the Lead3's vector 4) announces. In HLE
//! mode the UIF keeps plain latches for these registers; this model and its section exist in LLE mode alone.
//!
//! The rules come from the six builds' code (addresses RM-37 03.10's; RH-20 04.08's v4 at `0x01D44A` has the same
//! shape) and their runs:
//!
//! | Rule | Evidence |
//! |---|---|
//! | **5 words a frame each way** | \[C\] v4 (`0x01A0C8`) reads five by `RPT #4; MOV port(#821Bh), *CDP+` and writes five by `RPT #4; MOV *CDP+, port(#821Ch)` on the six builds, the DSP's only UIF accesses; its other two paths (flags `0x818D`/`0x81B6`) skip the read and still write the five |
//! | **a frame is one audio sample, the five words a 5× oversampled stream** | \[C\] v4 moves one word a frame through the downlink's circular buffer (descriptor `0x2E6E`, count `0x2E72` + 1) and the uplink's (`0x0E64`, `0x0E68` + 1); the routine `0x019FF8` filters between that word and the five \[D\] |
//! | **8,000 frames a second**, the words at 40 kHz | \[D\] the MCU caps a tone at 4,000 Hz (its `F3/00` builder: Hz × 4 capped at 16,000) and the DSP's speech codecs work at 8 kHz. Measured: the 988 Hz start-up beep is 988.04 Hz in the earpiece words at 40 kHz on the six builds (197.61 Hz at 8 kHz). The DSP's dither, one word whose sign alternates word by word (`0x01A34A`–`0x01A352`, a `RPTBLOCAL` over `ADD` and `MOV ‖ NEG`), sits at 20 kHz, outside any band the ear or the companion's filters pass |
//! | **the MCU starts the interface**: `UIFCRCR` (`+0x3A`) ← `0x3C00` | \[C\] the only value any build writes (RM-37 03.10, RH-20 04.08, in LLE and HLE mode), as the audio server sets up, just before the companion's audio registers are powered up over CBUS. The bits' meaning is \[U\]; the interface runs while any of bits 10–13 is set \[S\] |
//! | **and only while the companion powers a path** ([`UifCodec::set_paths`]: `AudioCtrlR` bit 12 for a sound, 13 for the microphone) | \[S\] the MCU sets bit 12 around every sound \[C: its CBUS writes, 03.10\], and bit 13 while a recording or a voice tag is open, clearing bit 12 once its prompt has sounded (RH-20 04.08's recorder: `0x3DCF` → `0x2DCF`) \[C\]. `UIFCRCR` is never cleared, and frames running on it alone would keep the DSP out of its deep sleep for good (its main loop skips the sleep after an audio frame), a standby no phone has \[D\] |
//! | **words are 16-bit two's complement** | \[S\] the DSP filters the microphone's words in Q15 and scales its earpiece words by a Q15 gain |
//! | **`UIFCSTR` (`+0x3E`) bit 2 is a frame sync** ([`SYNC`]) | \[C:fw\] the later DSP generation's vector-4 handler, on its first frame after an audio start, waits with interrupts masked for a rising edge of port `0x821F` bit 2, then writes `UIFCRCR` ← `0x7C00` (06.22 `0x01D373`–`0x01D385`, 04.94 `0x01D84E`–`0x01D860`, 5140 3.17 `0x01D596`–`0x01D5A8`); no other DSP code on the nine builds and no MCU code reads `UIFCSTR` \[C:fw, C:run\]. \[S\] the sync is high for half a frame from one word slot after each frame's end ([`UifCodec::sync_rise`], 650 ticks), and low while the interface is stopped. That is late enough that the handler's first read (113–438 ticks after the frame's end) finds it low, and early enough that the masked wait holds at most one MFI receive request (the rise by 759 ticks) \[C:run\]. A sync rising at the frame's end lost MFI requests during GPRS and reset the 3220, and a plain latch left the handler waiting for ever \[C:run\]. Bit 14 of `0x7C00` is \[U\]. |
//!
//! Chosen \[S\] where the code does not say:
//! - The first frame ends one frame period after the start. The words the DSP writes in a frame play over the next one
//!   (a double buffer). A read past a frame's five returns 0 and a write past them is dropped, each counted. A frame
//!   with no word is silence; one with fewer than five is filled with zeros (counted).
//! - The earpiece reaches the mixer through [`earpiece_pair`], in clips of [`BATCH`] frames ([`UifCodec::end_frame`]).
//!   The microphone's sample fills all five words of its frame (a hold; the DSP's filter decimates them), through the
//!   companion's microphone path ([`mic_word`]).
//! - A sound given to the microphone (a `--mic` file; a live microphone plays by time) starts when the microphone's
//!   path comes on, and again each time the phone's own sound ends with that path powered ([`UifCodec::mic_from`]).
//!   That is when a person speaks: after the recorder's start tone, after a voice tag's listen tone, when a call is
//!   answered. The machine cannot see when the DSP starts listening; without the second start a voice tag's word plays
//!   before it does. On every family the answer powers the microphone's path \[C:run\]; the later generation (the
//!   3220's 06.22, the 5140's, the 7250i's) keeps the ring's interface running, so a sound played from the ring's start
//!   would spend its first seconds on an unpowered microphone.
//!
//! TIKU's revision (`UIFCSTR` bit 0 set while the interface runs) is in [`tiku`].

pub mod tiku;

use ngfxe_emu_bus::{Fidelity, Rung, Side};
use ngfxe_emu_core::{Access, MasterId};

/// `UIFCTDB`'s offset: the microphone's words, read by the DSP.
pub const CTDB: u32 = super::CTDB;
/// `UIFCRDB`'s offset: the earpiece's words, written by the DSP.
pub const CRDB: u32 = super::CRDB;
/// `UIFCRCR`'s offset: the MCU's start.
pub const CRCR: u32 = super::CRCR;
/// `UIFCSER`'s offset: a latch here, which only the UPP2M's builds touch ([`super::wave`]).
pub const CSER: u32 = super::CSER;
/// `UIFCSTR`'s offset: a latch except bit 2, the frame sync while the interface runs ([`SYNC`]).
pub const CSTR: u32 = super::CSTR;
/// `UIFCSTR` bit 2: the frame sync the later DSP generation waits for ([`UifCodec::sync`]) \[C:fw for the poll, S for
/// the waveform\].
pub const SYNC: u16 = 0x0004;
/// The model's registers: `UIFCTDB` … `UIFCSTR`, `+0x36`–`+0x3F`.
pub const REGS: usize = 5;

/// Whether the UIF's offset `off` is one of the codec interface's registers (the node's LLE-mode dispatch).
#[must_use]
pub const fn owns(off: u32) -> bool {
    off >= CTDB && off < CSTR + 2
}

/// Words a frame, each way \[C\].
pub const FRAME_WORDS: usize = 5;
/// Frames a second: the DSP's audio samples \[D\].
pub const FRAME_HZ: u64 = 8_000;
/// The mixer's rate, to which the earpiece is brought (`ngfxe_part_audio::AUDIO_RATE`).
pub const OUT_RATE_HZ: u32 = 16_000;
/// Frames a clip to the mixer: 2 ms.
pub const BATCH: usize = 16;
/// The mixer's samples a clip: two a frame.
pub const CLIP: usize = 2 * BATCH;
/// `UIFCRCR`'s bits that start the interface \[S\]; the firmware writes `0x3C00`.
pub const RUN_BITS: u16 = 0x3C00;
/// The section leaf (LLE mode only): the UIF's `codec` sub-section.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("uif", "codec", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 2;

/// Its known-limitations row (`ngfxe-ip-upp::uif.codec`): the frames' pace and the words' paths follow the DSP's code;
/// the companion's converters and filters are not modelled, and of its gains and routing only the microphone's path
/// ([`mic_word`]).
pub const FIDELITY: Fidelity = Fidelity {
    device: "uif.codec",
    rung: Rung::L1,
    target: Rung::L2,
};

/// `AudioCtrlR`'s microphone converter's power, `ADCEna` (bit 13) \[C: the MCU's writes; C:fw: its name, Phoenix's\].
pub const ADC_ENA: u16 = 0x2000;
/// `AudioCtrlR`'s `MicGainCtrl` (bits 7–4): the microphone's second amplifier, 1.5 dB a step from 0 dB \[C:fw:
/// Phoenix's\].
pub const MIC_GAIN_SHIFT: u32 = 4;

/// The microphone path's gain in Q16 for `[amp1][MicGainCtrl]`, `amp1` 0 for 0 dB and 1 for 20 dB:
/// `10^((20 amp1 + 1.5 MicGainCtrl − 38) / 20) / 2.265 · 65536`, rounded. It is relative to the internal microphone at
/// `MicGainCtrl` 12 (38 dB, [`MIC_REF_Q16`]) \[C:fw: the steps, Phoenix's; C: 2.265, v4's decimator at 1 kHz on 04.08
/// and 06.34; S: the reference\].
pub const MIC_GAIN_Q16: [[u32; 16]; 2] = [
    [
        364, 433, 515, 612, 727, 864, 1027, 1220, 1450, 1724, 2048, 2435, 2893, 3439, 4087, 4857,
    ],
    [
        3643, 4329, 5145, 6115, 7268, 8638, 10266, 12201, 14501, 17235, 20484, 24345, 28934, 34388, 40871, 48575,
    ],
];

/// The reference's gain, `65536 / 2.265`: the internal microphone as the MCU programs it for a recording, a voice tag
/// or a call (MIC1, 20 dB, `MicGainCtrl` 12: 38 dB) \[C: the MCU's writes\]. There the host's full scale sits at the
/// DSP's headroom: ×1/2.265 undoes v4's decimator's gain at 1 kHz, so a full-scale host sound fills the DSP's uplink
/// without overflowing it \[S\].
pub const MIC_REF_Q16: u32 = MIC_GAIN_Q16[1][12];

/// The microphone input `AudioCtrlR` selects and its first amplifier, from `MicSel` (bits 14, 11, 10): `Some(amp1)` (0:
/// 0 dB, 1: 20 dB) for 1 MIC2 0 dB, 2 MIC2 20 dB, 3 MIC1 (always 20 dB), 4 MIC3 0 dB, 5 MIC3 20 dB; `None` for 0 (no
/// input) and 6–7 (none in the table) \[C:fw: Phoenix's help, its table of the inputs' bits; C: the MCU writes 3 for
/// the internal microphone and 2 for a headset's\].
#[must_use]
const fn mic_select(audio_ctrl: u16) -> Option<usize> {
    let sel = (audio_ctrl >> 12 & 0b100) | (audio_ctrl >> 10 & 0b11);
    match sel {
        1 | 4 => Some(0),
        2 | 3 | 5 => Some(1),
        _ => None,
    }
}

/// The microphone's word the DSP reads for the host's `sample`, through the companion's path as `audio_ctrl`
/// (`AudioCtrlR`) sets it: the input `MicSel` selects, its first amplifier's 0 or 20 dB and `MicGainCtrl`'s 0–22.5 dB
/// in 1.5 dB steps \[C:fw: Phoenix's UEM audio-routing component, its help's tables and gain names: Nokia's service
/// software, facts only\]. The word is the sample times [`MIC_GAIN_Q16`], rounded and saturated; the loudest setting,
/// 42.5 dB, is ×0.741 of the host's scale, inside the converter's full scale. No input selected, or the converter off
/// (`ADCEna` clear), is silence \[S\].
#[must_use]
pub const fn mic_word(sample: i16, audio_ctrl: u16) -> u16 {
    if audio_ctrl & ADC_ENA == 0 {
        return 0;
    }
    let Some(amp1) = mic_select(audio_ctrl) else {
        return 0;
    };
    let g = MIC_GAIN_Q16[amp1][((audio_ctrl >> MIC_GAIN_SHIFT) & 0xF) as usize] as i64;
    let v = (sample as i64 * g + 0x8000) >> 16;
    let v = if v > i16::MAX as i64 {
        i16::MAX as i64
    } else if v < i16::MIN as i64 {
        i16::MIN as i64
    } else {
        v
    };
    v as i16 as u16
}

/// The mixer's two samples, 2.5 words apart, for the frame of earpiece words `cur` (40 kHz) after `prev` (0 after
/// silence) \[S\]: `[1 2 2 2 2 1] / 10` over `prev`'s five and `cur`'s first, then `[1 2 2 2 2 2 1] / 12` centred on
/// `cur`'s first, in integer division. Both are unity at DC and 0 at 20 kHz, where the DSP's dither sits (−0.3 dB at
/// 988 Hz, −3 dB near 3.1 kHz). The HLE audio path keeps a copy (`ngfxe_dsp_hle_mdi::audio::v4`, a layer that may not
/// reach this one); the trials' `hle_audio` holds the two equal.
#[must_use]
pub fn earpiece_pair(prev: &[i32; FRAME_WORDS], cur: &[i32; FRAME_WORDS]) -> [i32; 2] {
    // word j of the stream, j in -5..5: the previous frame's, then this one's
    let w = |j: i32| {
        let k = (j + FRAME_WORDS as i32) as usize;
        if j < 0 { prev[k] } else { cur[j as usize] }
    };
    let y0 = (w(-5) + 2 * (w(-4) + w(-3) + w(-2) + w(-1)) + w(0)) / 10;
    let y1 = (w(-3) + 2 * (w(-2) + w(-1) + w(0) + w(1) + w(2)) + w(3)) / 12;
    [y0, y1]
}

/// The codec interface.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
pub struct UifCodec {
    /// Machine ticks a frame: one audio sample at [`FRAME_HZ`] on the build's clock.
    #[fact("the codec interface's frame period in machine ticks")]
    pub frame_ticks: u64,
    /// Master ticks a machine tick ([`crate::clock::MASTER_PER_TICK`]), a fact of the section.
    #[fact("master ticks a machine tick")]
    pub master_per_tick: u64,
    /// The five registers' latches, `UIFCTDB` first: what a write left, what the MCU reads.
    #[whole]
    pub reg: [u16; REGS],
    /// The interface enable, from the die's reset behaviour or `UIFCRCR`'s [`RUN_BITS`].
    #[state]
    pub enabled: bool,
    /// The companion's codec is powered, as the node last saw it: either path.
    #[state]
    pub powered: bool,
    /// The sound's path is powered (`AudioCtrlR` bit 12), as [`UifCodec::set_paths`] or
    /// [`UifCodec::set_paths_beside`] last saw it.
    #[state]
    pub earpiece: bool,
    /// The microphone's path is powered (bit 13).
    #[state]
    pub mic_path: bool,
    /// The frame (counted from the start, wrapping) at which a sound given to the microphone begins: where the
    /// microphone's path came on, or where the phone's own sound last ended with it powered. After a restart with the
    /// path on it lies before the start, so the sound runs on.
    #[state]
    pub mic_from: u64,
    /// The interface runs: started and powered.
    #[state]
    pub on: bool,
    /// The machine tick it started at.
    #[state]
    pub start: u64,
    /// Frames ended since it started.
    #[state]
    pub frames: u64,
    /// The microphone's words of the frame being read.
    #[whole]
    pub rx: [u16; FRAME_WORDS],
    /// Of them read.
    #[state]
    pub rx_n: u8,
    /// The earpiece's words written in this frame.
    #[whole]
    pub tx: [u16; FRAME_WORDS],
    /// Of them written.
    #[state]
    pub tx_n: u8,
    /// The previous frame's earpiece words (the filters' history; zeros after silence).
    #[whole]
    pub prev: [u16; FRAME_WORDS],
    /// The clip being filled: two mixer samples a frame.
    #[whole]
    pub clip: [u16; CLIP],
    /// Of its frames filled.
    #[state]
    pub clip_frames: u8,
    /// Of them, frames not silent: either mixer sample not 0.
    #[state]
    pub clip_heard: u8,
    /// Starts.
    #[state]
    pub n_starts: u64,
    /// Stops.
    #[state]
    pub n_stops: u64,
    /// The microphone's sound started again after the phone's own.
    #[state]
    pub n_mic_starts: u64,
    /// Frames ended.
    #[state]
    pub n_frames: u64,
    /// Frames the DSP wrote any word in.
    #[state]
    pub n_played: u64,
    /// Of them, frames with fewer than five words.
    #[state]
    pub n_short: u64,
    /// Words the DSP read from `UIFCTDB`.
    #[state]
    pub n_read: u64,
    /// Reads past a frame's five.
    #[state]
    pub n_underrun: u64,
    /// Words the DSP wrote to `UIFCRDB`.
    #[state]
    pub n_written: u64,
    /// Writes past a frame's five.
    #[state]
    pub n_overrun: u64,
    /// Clips handed to the mixer.
    #[state]
    pub n_clips: u64,
}

impl UifCodec {
    /// The interface stopped, for machine ticks at `machine_hz`.
    #[must_use]
    pub fn new(machine_hz: u64) -> UifCodec {
        UifCodec {
            frame_ticks: (machine_hz / FRAME_HZ).max(1),
            master_per_tick: crate::clock::MASTER_PER_TICK,
            reg: [0; REGS],
            enabled: false,
            powered: false,
            earpiece: false,
            mic_path: false,
            mic_from: 0,
            on: false,
            start: 0,
            frames: 0,
            rx: [0; FRAME_WORDS],
            rx_n: 0,
            tx: [0; FRAME_WORDS],
            tx_n: 0,
            prev: [0; FRAME_WORDS],
            clip: [0; CLIP],
            clip_frames: 0,
            clip_heard: 0,
            n_starts: 0,
            n_stops: 0,
            n_mic_starts: 0,
            n_frames: 0,
            n_played: 0,
            n_short: 0,
            n_read: 0,
            n_underrun: 0,
            n_written: 0,
            n_overrun: 0,
            n_clips: 0,
        }
    }

    const fn index(off: u32) -> usize {
        ((off - CTDB) >> 1) as usize
    }

    /// A read of the register at `a.off` by either master (`dsp` the DSP's): the DSP's `UIFCTDB` read takes the next
    /// microphone word of the frame (0 past its five, counted); `UIFCSTR`'s bit 2 is the frame sync at the access's
    /// machine tick ([`UifCodec::sync`]); every other read is the latch's.
    pub fn read(&mut self, a: &Access, dsp: MasterId) -> u32 {
        let off = a.off & !1;
        if off == CTDB && Side::of(a, dsp) == Side::Dsp {
            self.n_read = self.n_read.wrapping_add(1);
            let Some(&w) = self.rx.get(usize::from(self.rx_n)) else {
                self.n_underrun = self.n_underrun.wrapping_add(1);
                return 0;
            };
            self.rx_n += 1;
            self.reg[0] = w;
            return u32::from(w);
        }
        if off == CSTR {
            return u32::from(self.cstr(crate::clock::ticks(a.time)));
        }
        u32::from(self.reg.get(Self::index(off)).copied().unwrap_or(0))
    }

    /// The frame sync at machine tick `now`: high for half a frame from [`UifCodec::sync_rise`] ticks after each
    /// frame's end (frames counted from the interface's start), low while the interface is stopped. A function of the
    /// time and the start alone, not state.
    #[must_use]
    pub const fn sync(&self, now: u64) -> bool {
        if !self.on {
            return false;
        }
        let ft = if self.frame_ticks == 0 { 1 } else { self.frame_ticks };
        self.sync_phase(now, ft) < ft / 2
    }

    /// Where in each frame the sync rises: one word slot (a fifth of the frame: 650 machine ticks, 25 µs, at 26 MHz)
    /// after the frame's end, where `HW_AudioInt` is raised \[S\].
    #[must_use]
    pub const fn sync_rise(&self) -> u64 {
        self.frame_ticks / FRAME_WORDS as u64
    }

    /// The sync's own phase at machine tick `now` in a frame of `ft` ticks: 0 at its rise, `ft / 2` at its fall.
    const fn sync_phase(&self, now: u64, ft: u64) -> u64 {
        let rise = self.sync_rise() % ft;
        (now.saturating_sub(self.start) % ft + ft - rise) % ft
    }

    /// How long the frame sync holds, so the DSP's poll of it can be passed in closed form: the first machine tick
    /// after `now` at which [`UifCodec::sync`] may change by time alone. That is its next edge while the interface runs
    /// (before the start, its first rise), and `u64::MAX` while it is stopped, since only a write starts it. Pure: a
    /// start, stop or reset moves the answer, never a read.
    #[must_use]
    pub const fn sync_steady(&self, now: u64) -> u64 {
        if !self.on {
            return u64::MAX;
        }
        let ft = if self.frame_ticks == 0 { 1 } else { self.frame_ticks };
        let half = ft / 2;
        let base = if now > self.start { now } else { self.start };
        let phase = self.sync_phase(base, ft);
        let to = if phase < half { half - phase } else { ft - phase };
        base.saturating_add(to)
    }

    /// A read of `UIFCSTR` at machine tick `now` and how long it holds: the value [`UifCodec::read`] gives, and the
    /// first tick at which a read may differ by time alone ([`UifCodec::sync_steady`]; the latch moves only at a
    /// write). Pure.
    #[must_use]
    pub const fn cstr_steady(&self, now: u64) -> (u16, u64) {
        (self.cstr(now), self.sync_steady(now))
    }

    /// `UIFCSTR` as read at machine tick `now`: its latch, bit 2 the frame sync while the interface runs.
    const fn cstr(&self, now: u64) -> u16 {
        // UIFCSTR: the last of the five latches
        let latch = self.reg[REGS - 1];
        if !self.on {
            return latch;
        }
        (latch & !SYNC) | if self.sync(now) { SYNC } else { 0 }
    }

    /// A write of `value` to the register at `a.off` (`dsp` the DSP's master): the DSP's `UIFCRDB` word joins the
    /// frame (dropped past its five, counted); a `UIFCRCR` write whose [`RUN_BITS`] start the interface starts it at
    /// the access's machine tick, and one that clears them all stops it; every write latches.
    pub fn write(&mut self, a: &Access, value: u32, dsp: MasterId) {
        let off = a.off & !1;
        let v = value as u16;
        if let Some(r) = self.reg.get_mut(Self::index(off)) {
            *r = v;
        }
        match off {
            CRDB if Side::of(a, dsp) == Side::Dsp => {
                self.n_written = self.n_written.wrapping_add(1);
                if let Some(w) = self.tx.get_mut(usize::from(self.tx_n)) {
                    *w = v;
                    self.tx_n += 1;
                } else {
                    self.n_overrun = self.n_overrun.wrapping_add(1);
                }
            }
            CRCR => {
                let now = crate::clock::ticks(a.time);
                self.enabled = v & RUN_BITS != 0;
                self.follow(now);
            }
            _ => {}
        }
    }

    /// The companion's codec powered or not, as the node sees it at machine tick `now`: the interface runs while it is
    /// and the MCU has started it.
    pub fn set_powered(&mut self, now: u64, powered: bool) {
        if self.powered != powered {
            self.powered = powered;
            self.follow(now);
        }
    }

    /// The companion's paths as the node sees them at machine tick `now` (`AudioCtrlR` bits 12 and 13); the codec is
    /// powered while either is. The microphone's path coming on, or the sound's path clearing while the microphone's
    /// stays powered, starts a sound given to the microphone from the next frame.
    pub fn set_paths(&mut self, now: u64, earpiece: bool, mic: bool) {
        self.set_clocked(now, earpiece || mic, earpiece, mic);
    }

    /// [`UifCodec::set_paths`] for an interface that runs from its start whatever the companion powers (TIKU's): the
    /// paths only start the sound given to the microphone.
    pub fn set_paths_beside(&mut self, now: u64, earpiece: bool, mic: bool) {
        self.set_clocked(now, true, earpiece, mic);
    }

    /// [`UifCodec::set_paths`] for a node that knows the interface's own clock: it runs while `clocked`, whatever the
    /// companion powers.
    pub fn set_clocked(&mut self, now: u64, clocked: bool, earpiece: bool, mic: bool) {
        let was_on = self.on;
        let comes_on = mic && !self.mic_path;
        let sound_ends = was_on && self.earpiece && !earpiece && mic;
        self.earpiece = earpiece;
        self.mic_path = mic;
        self.set_powered(now, clocked);
        if self.on && (comes_on || sound_ends) {
            self.mic_from = self.frames;
            if was_on {
                self.n_mic_starts = self.n_mic_starts.wrapping_add(1);
            }
        }
    }

    /// The interface started at `now` when both its conditions hold and it was stopped; stopped when either fails.
    fn follow(&mut self, now: u64) {
        let run = self.enabled && self.powered;
        if run && !self.on {
            // the microphone's path on through the stop: the sound runs on from where it stood
            let heard = if self.mic_path { self.mic_sample() } else { 0 };
            self.on = true;
            self.start = now;
            self.frames = 0;
            self.mic_from = 0u64.wrapping_sub(heard);
            self.rx = [0; FRAME_WORDS];
            self.rx_n = 0;
            self.tx_n = 0;
            self.prev = [0; FRAME_WORDS];
            self.clip_frames = 0;
            self.clip_heard = 0;
            self.n_starts = self.n_starts.wrapping_add(1);
        } else if !run && self.on {
            self.on = false;
            self.n_stops = self.n_stops.wrapping_add(1);
        }
    }

    /// A side-effect-free read (a debugger's): the latch, or `UIFCTDB`'s next word. `UIFCSTR` reads its latch without
    /// the sync, which depends on the time.
    #[must_use]
    pub fn peek(&self, off: u32) -> u32 {
        let off = off & !1;
        if off == CTDB {
            return u32::from(self.rx.get(usize::from(self.rx_n)).copied().unwrap_or(0));
        }
        u32::from(self.reg.get(Self::index(off)).copied().unwrap_or(0))
    }

    /// The machine tick the running frame ends at; `u64::MAX` while the interface is stopped.
    #[must_use]
    pub fn due(&self) -> u64 {
        if !self.on {
            return u64::MAX;
        }
        self.start
            .saturating_add(crate::clock::mul_sat(self.frames.saturating_add(1), self.frame_ticks))
    }

    /// Whether the companion's microphone path is powered (`AudioCtrlR` bit 13, as [`UifCodec::set_paths`] last saw
    /// it): the phone is listening.
    #[must_use]
    pub const fn mic_path(&self) -> bool {
        self.mic_path
    }

    /// The microphone's sample the next frame holds: the frames ended since [`UifCodec::mic_from`], counting those
    /// before a restart with the path on.
    #[must_use]
    pub const fn mic_sample(&self) -> u64 {
        self.frames.wrapping_sub(self.mic_from)
    }

    /// Ends the frame at [`UifCodec::due`]; `mic` is the microphone's sample for the next frame. The frame's earpiece
    /// words join the clip as two mixer samples ([`earpiece_pair`], 62.5 µs behind the frame). A full clip with a heard
    /// frame comes back as `Some`, to play from now at [`OUT_RATE_HZ`]: 2 ms late, never behind what the mixer
    /// rendered. The caller raises `HW_AudioInt`.
    pub fn end_frame(&mut self, mic: u16) -> Option<[i16; CLIP]> {
        let n = usize::from(self.tx_n);
        let cur: [i32; FRAME_WORDS] = core::array::from_fn(|k| if k < n { i32::from(self.tx[k] as i16) } else { 0 });
        if n != 0 {
            self.n_played = self.n_played.wrapping_add(1);
            if n < FRAME_WORDS {
                self.n_short = self.n_short.wrapping_add(1);
            }
        }
        // the previous frame's words (0 after silence), then this one's
        let prev = self.prev.map(|x| i32::from(x as i16));
        let [y0, y1] = earpiece_pair(&prev, &cur);
        let k = 2 * usize::from(self.clip_frames);
        self.clip[k] = y0 as i16 as u16;
        self.clip[k + 1] = y1 as i16 as u16;
        // a frame is heard when either sample is not silence (the DSP's idle words, its dither alone, are silence)
        if y0 != 0 || y1 != 0 {
            self.clip_heard += 1;
        }
        self.prev = cur.map(|x| x as i16 as u16);
        self.clip_frames += 1;
        let out = if usize::from(self.clip_frames) == BATCH {
            let heard = self.clip_heard != 0;
            self.clip_frames = 0;
            self.clip_heard = 0;
            heard.then(|| {
                self.n_clips = self.n_clips.wrapping_add(1);
                self.clip.map(|x| x as i16)
            })
        } else {
            None
        };
        self.tx_n = 0;
        self.rx = [mic; FRAME_WORDS];
        self.rx_n = 0;
        self.frames = self.frames.wrapping_add(1);
        self.n_frames = self.n_frames.wrapping_add(1);
        out
    }

    /// The UPP's reset: the interface stopped, its latches and frames cleared. The companion's power (not the UPP's)
    /// and the counts stay.
    pub fn reset(&mut self) {
        self.reg = [0; REGS];
        self.enabled = false;
        self.on = false;
        self.frames = 0;
        self.mic_from = 0;
        self.rx = [0; FRAME_WORDS];
        self.rx_n = 0;
        self.tx_n = 0;
        self.prev = [0; FRAME_WORDS];
        self.clip_frames = 0;
        self.clip_heard = 0;
    }

    /// The model's report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "uif.codec {} ({} start(s), {} stop(s), the microphone's sound started again {} time(s)); {} frame(s) of {} \
             word(s) every {} machine tick(s) ({} Hz); the DSP read {} microphone word(s) ({} past a frame), wrote {} \
             earpiece word(s) ({} past a frame) in {} frame(s) ({} short); {} clip(s) to the mixer",
            if self.on { "running" } else { "stopped" },
            self.n_starts,
            self.n_stops,
            self.n_mic_starts,
            self.n_frames,
            FRAME_WORDS,
            self.frame_ticks,
            FRAME_HZ,
            self.n_read,
            self.n_underrun,
            self.n_written,
            self.n_overrun,
            self.n_played,
            self.n_short,
            self.n_clips
        )
    }
}
