// SPDX-License-Identifier: MPL-2.0

//! The phone's sound in LLE mode: the codec interface of the 2G body's UIF (`ngfxe_ip_upp::uif::codec::UifCodec`),
//! whose frames carry the DSP's words to the power chip's converters, and the mixer the host hears
//! (`ngfxe_part_audio::Audio`), which plays the clips they fill ([`Sound`]). The interface stands at the UPP's offsets
//! and the DSP serves it as the UPP's does, so the model is the UPP's, run by the UPP node's rule. Addresses are
//! 4.0421.4's.
//!
//! | Rule | Evidence |
//! |---|---|
//! | `HW_AudioInt` ([`wiring::UIF_CODEC`]) announces each frame | \[C:fw\] the DSP's vector 4 handler (`0x019EAC`) serves it and acknowledges its bit (`0x01A288`) |
//! | five words a frame each way | \[C:fw\] the handler reads five of `UIFCTDB` (`0x019F28`) and writes five to `UIFCRDB` (`0x01A27C`); the program names no other register of the interface |
//! | the MCU writes `UIFCRCR` ← `0x3C00` | \[C:fw\] the cellular software's `0x52A29DAC`, the one routine that names the register, once it has switched the interface's clock off |
//! | it is taken as started from reset | \[S\] a phone's first sound needs no write to `UIFCRCR`: a 6600 that an alarm switches on plays the alarm before there is one \[C:run\] |
//! | it runs on its own clock, `CTSIMCUCCSR2`/`CCCR2` bit 4 | \[C:fw\] the cellular software sets the bit (`0x52A29DA0`, by `0x52A2E230`; the 6600's `0x52A2B078`) for a sound or for its check of the accessories, clears it (`0x52A29DAC`) some time after the last sound, and keeps a byte that says whether it is set (`0x800CC638`; the 6600's `0x800C6DC0`), 0 at power-on. \[D\] that the bit is the interface's clock: from that order, and from the GPRS cipher's bit 7, set only while the cipher works (`0x52A7BB7A` to `0x52A7BC1E`). C:run: the 7610's recorders power the microphone's converter 8 to 9 ms before they set it |
//! | the DSP holds that clock on, `CTSIDSPCCSR2`/`CCCR2` bit 14 | \[C:fw\] the handler sets the bit as it begins (`0x019EE5`) and clears it at its end (`0x01A295`), but not while its serial port carries the sound (`0x01A28D`): the start of that port sets bits 14 and 15 (`0x82E1F7`), its stop clears them (`0x82E251`). \[D\] that it is the interface's clock: C:run, the cellular software clears its own bit as a call is answered on a Bluetooth headset, and the DSP, which lets this interface's request through for that sound too (`ngfxe_ip_lead3::pcm`), has nothing else to go by |
//! | the clock alone runs it, whatever converters the power chip has on: these say what is heard and what the microphone gives | C:run: a call taken at a Bluetooth headset before its ringing sounds powers no converter, and the DSP serves its serial port at this interface's frames |
//!
//! The host hears what the DSP writes, whichever output the phone plays it on, as loud as the phone's setting of that
//! output is from its default (`ngfxe_pmic_uem::level`), as on the UPP, and nothing while no output leads to an ear
//! (`Devs::sound_out`). Each frame's microphone word is the microphone's sample through the power chip's microphone path
//! (`ngfxe_ip_upp::uif::codec::mic_word`), the phone's own or a headset's, whichever it selects
//! (`ngfxe_pmic_uem::Uem::codec_control`). The microphone
//! (`ngfxe_part_audio::Mic`) is a `--mic` file, the built-in "Test phrase" (no `--mic`, `crate::sounds`), the host's
//! live sound or silence; with the path off, or with silence, the word is 0, as before the microphone was fitted
//! (known-limitations row `ngfxe-node-wd2::codec`).

use alloc::boxed::Box;
use core::fmt;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::{Effects, ResultCode, lle};
use ngfxe_ip_upp::ctsi::Ctsi;
use ngfxe_ip_upp::uif::codec::{self, UifCodec};
use ngfxe_part_audio::{Audio, Mic, SourceId};
use ngfxe_pmic_uem::audio::{CODEC_ON, MIC_ON};
use ngfxe_pmic_uem::level::{self, SoundOut, Volume};

use crate::wiring;

/// The sound's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the UPP's codec interface by its node's rule: one stream whatever output is on; the microphone through the UPP's
    // path model
    Fidelity {
        device: "codec",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The codec interface's clock in `CTSIMCUCCSR2`/`CCCR2`'s word.
pub(crate) const CLOCK: u16 = 0x0010;

/// The DSP's hold on it in `CTSIDSPCCSR2`/`CCCR2`'s word.
const HOLD: u16 = 0x4000;

/// Whether the codec interface has its clock: the MCU gives it ([`CLOCK`]) or the DSP holds it on ([`HOLD`]).
pub(crate) fn clocked(ctsi: &Ctsi) -> bool {
    ctsi.cc2 & CLOCK != 0 || ctsi.dsp_half().is_some_and(|d| d.cc2 & HOLD != 0)
}

/// What the codec interface runs by: the power chip's converters and microphone path, `power`
/// (`ngfxe_pmic_uem::Uem::codec_control`), while it has its clock ([`clocked`]); nothing without.
pub(crate) fn control(power: u16, ctsi: &Ctsi) -> Option<u16> {
    clocked(ctsi).then_some(power)
}

/// The codec interface and the mixer behind it.
pub struct Sound {
    /// UIF's codec interface, which answers its five registers in LLE mode (`owns`).
    pub codec: UifCodec,
    /// The mixer (boxed: no build frame holds it by value).
    pub mixer: Box<Audio>,
    /// The interface's source in the mixer (wiring).
    source: SourceId,
    /// How loud each way out plays (wiring).
    volume: Volume,
    /// A Bluetooth headset's, the DSP's serial port's words (`crate::voice`; wiring).
    headset: SourceId,
}

/// Whether the codec interface answers UIF's register at `off`: its five, in LLE mode. Without it no DSP serves the
/// frames, and UIF's latches answer them.
#[must_use]
pub(crate) const fn owns(off: u32) -> bool {
    lle::DSP_LLE && codec::owns(off)
}

impl Sound {
    /// The interface as at reset ([`Sound::reset`]) and the mixer silent, on a node of `machine_hz` ticks a second whose
    /// board plays its sounds as loud as `volume` says.
    ///
    /// # Errors
    ///
    /// The mixer's: it refuses the clock or has no source left.
    pub(crate) fn new(machine_hz: u64, volume: Volume) -> Result<Sound, ResultCode> {
        let mut mixer = Box::new(Audio::new(u32::try_from(machine_hz).unwrap_or(0))?);
        let source = mixer.source("codec").ok_or(ResultCode::ErrNomem)?;
        let headset = mixer.source("headset").ok_or(ResultCode::ErrNomem)?;
        let mut codec = UifCodec::new(machine_hz);
        codec.enabled = true;
        Ok(Sound {
            codec,
            mixer,
            source,
            volume,
            headset,
        })
    }

    /// The chip's reset, or its supplies gone, at node tick `now`: the interface taken as started (the module's table),
    /// and nothing sounding.
    pub(crate) fn reset(&mut self, now: u64) {
        self.codec.reset();
        self.codec.enabled = true;
        self.mixer.stop_all(now);
    }

    /// The device phase's codec interface at node tick `now`, its clock and the power chip's converters at `control`
    /// ([`control`]), its sound leaving the power chip by `out` (`Devs::sound_out`): each frame ended by then joins its
    /// clip, which goes to the mixer once full, at the volume the phone's writes set, silent while `out` is `None`, so
    /// that nothing of it reaches an ear; the microphone's
    /// next sample from `mic` goes in through the power chip's microphone path (`ngfxe_ip_upp::uif::codec::mic_word`,
    /// silence while the path is off), and the frame raises its interrupt; then the interface follows its clock and the
    /// converters.
    pub(crate) fn tick(&mut self, now: u64, control: Option<u16>, out: Option<SoundOut>, mic: &Mic, fx: &mut Effects) {
        let power = control.unwrap_or(0);
        let gain = out.map_or(level::SILENT, |out| self.volume.gain(Some(out)));
        while self.codec.due() <= now {
            let at = self.codec.due();
            let mut heard = [0i16];
            if mic.is_live() {
                mic.read_heard(at, 0, &mut heard);
            } else {
                mic.read(u32::try_from(self.codec.mic_sample()).unwrap_or(u32::MAX), &mut heard);
            }
            let word = codec::mic_word(heard[0], power);
            if let Some(mut clip) = self.codec.end_frame(word).filter(|_| power & CODEC_ON != 0) {
                level::scale(&mut clip, gain);
                // a full queue refuses and counts the clip
                let _ = self.mixer.pcm(self.source, at, codec::OUT_RATE_HZ, &clip);
            }
            fx.raise(wiring::UIF_CODEC);
        }
        self.codec
            .set_clocked(now, control.is_some(), power & CODEC_ON != 0, power & MIC_ON != 0);
    }

    /// A Bluetooth headset's words `clip` behind the one before them, the last of them at node tick `at`.
    pub(crate) fn headset(&mut self, at: u64, clip: &[i16]) {
        const { assert!(2 * ngfxe_ip_lead3::pcm::RATE_HZ == ngfxe_part_audio::AUDIO_RATE) }
        // a full queue refuses and counts the clip
        let _ = self.mixer.stream(self.headset, at, clip);
    }

    /// The running frame's end, in node ticks; never while the interface is stopped.
    #[must_use]
    pub(crate) fn due(&self) -> u64 {
        self.codec.due()
    }

    /// The sound's report lines: the interface's, then the mixer's.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub(crate) fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        self.codec.report(f)?;
        self.mixer.report(f)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use ngfxe_emu_core::{
        Access, AccessAttrs, AccessKind, AddrSpace, BusChange, Ctx, EffectSink, MasterId, NetId, Origin, Width,
    };
    use ngfxe_ip_upp::clock;
    use ngfxe_ip_upp::uif::codec::{CRCR, CRDB, CTDB, FRAME_WORDS};

    use super::*;
    use crate::masters::{DSP, MCU};

    /// A frame in node ticks: 125 µs.
    const FRAME: u64 = 3_250;

    /// The lines a drain raises, in order.
    #[derive(Default)]
    struct Raised(Vec<NetId>);

    impl EffectSink for Raised {
        fn raise(&mut self, net: NetId) {
            self.0.push(net);
        }
        fn lower(&mut self, _: NetId) {}
        fn bus_change(&mut self, _: BusChange) {}
    }

    /// The earpiece on, which the rig's board has no default for: the words are heard as they come.
    const EAR: SoundOut = SoundOut {
        output: level::Output::Ear,
        mic: false,
        code: 0,
    };

    /// The sound with its context, as the node's device phase runs it.
    struct Rig {
        s: Sound,
        mic: Mic,
        cx: Ctx,
        raised: Raised,
    }

    impl Rig {
        fn new() -> Rig {
            Rig {
                s: Sound::new(crate::TIME_BASE.step_hz(), Volume::default()).expect("its clock"),
                mic: Mic::default(),
                cx: Ctx::new("t"),
                raised: Raised::default(),
            }
        }

        /// An access of `master`'s to the interface's register at `off`, at node tick `now`.
        fn access(off: u32, kind: AccessKind, master: MasterId, now: u64) -> Access {
            Access {
                master,
                space: AddrSpace::Io,
                off,
                width: Width::W16,
                kind,
                attrs: AccessAttrs::CPU,
                origin: Origin::default(),
                time: clock::time(now),
            }
        }

        fn wr(&mut self, master: MasterId, off: u32, v: u16, now: u64) {
            let a = Rig::access(off, AccessKind::Write, master, now);
            self.s.codec.write(&a, u32::from(v), DSP);
        }

        fn rd(&mut self, off: u32, now: u64) -> u16 {
            let a = Rig::access(off, AccessKind::Read, DSP, now);
            self.s.codec.read(&a, DSP) as u16
        }

        fn tick(&mut self, now: u64, control: Option<u16>) {
            self.tick_to(now, control, Some(EAR));
        }

        fn tick_to(&mut self, now: u64, control: Option<u16>, out: Option<SoundOut>) {
            self.s.tick(now, control, out, &self.mic, &mut self.cx.fx);
            self.cx.drain(&mut self.raised);
        }
    }

    /// The interface runs once the MCU has started it and it has its clock; each frame raises the DSP's source, and the
    /// words the DSP writes in it reach the mixer in clips of sixteen frames while the sound's converter is on. It stops
    /// with the clock.
    #[test]
    fn the_dsp_s_words_reach_the_mixer() {
        let mut r = Rig::new();
        r.wr(MCU, CRCR, 0x3C00, 10);
        r.tick(10, None);
        assert_eq!(r.s.due(), u64::MAX, "started, no clock");
        r.tick(100, Some(CODEC_ON));
        assert_eq!(r.s.due(), 100 + FRAME);
        for n in 1..=codec::BATCH as u64 {
            let end = 100 + n * FRAME;
            for k in 0..FRAME_WORDS {
                assert_eq!(r.rd(CTDB, end - 700 + k as u64), 0, "no microphone");
            }
            for _ in 0..FRAME_WORDS {
                r.wr(DSP, CRDB, 1_000, end - 600);
            }
            r.tick(end - 1, Some(CODEC_ON));
            assert_eq!(r.raised.0.len() as u64, n - 1, "not before the frame's end");
            r.tick(end, Some(CODEC_ON));
            assert_eq!(r.raised.0.len() as u64, n);
        }
        assert!(r.raised.0.iter().all(|&net| net == wiring::UIF_CODEC));
        let c = r.s.mixer.source_counters(r.s.source).expect("its source");
        assert_eq!((c.n_clips, c.n_late, c.n_dropped), (1, 0, 0));
        // heard at their level, but for the two samples the filters rise in
        let mut heard = Vec::new();
        r.s.mixer.render(100 + 40 * FRAME, |b| heard.extend_from_slice(b));
        assert_eq!(heard.iter().filter(|&&x| x == 1_000).count(), codec::CLIP - 2);
        // the converter off: the DSP is asked for its words as before, and nobody hears them
        for n in 17..=32 {
            for _ in 0..FRAME_WORDS {
                r.wr(DSP, CRDB, 1_000, 100 + n * FRAME - 600);
            }
            r.tick(100 + n * FRAME, Some(0));
        }
        assert_eq!((r.s.due(), r.raised.0.len()), (100 + 33 * FRAME, 32));
        assert_eq!(r.s.mixer.source_counters(r.s.source).expect("its source").n_clips, 1);
        r.tick(100 + 33 * FRAME, None);
        assert_eq!((r.s.due(), r.raised.0.len()), (u64::MAX, 33), "the clock off");
    }

    /// From reset the interface runs with its clock, whether or not the MCU has started it: a phone that an
    /// alarm switches on may play the alarm without that write.
    #[test]
    fn the_interface_is_started_from_reset() {
        let mut r = Rig::new();
        r.tick(10, None);
        assert_eq!(r.s.due(), u64::MAX, "no clock");
        r.tick(100, Some(CODEC_ON));
        assert_eq!(r.s.due(), 100 + FRAME);
        r.s.reset(200);
        assert_eq!(r.s.due(), u64::MAX, "the reset ends its frame");
        r.tick(200, None);
        r.tick(300, Some(CODEC_ON));
        assert_eq!(r.s.due(), 300 + FRAME, "after a reset too");
    }

    /// The microphone's sample reaches the DSP through the power chip's microphone path: each frame's five words are the
    /// sample through its input and gains while the path is on, and silence once it is off.
    #[test]
    fn the_microphone_reaches_the_dsp_through_its_path() {
        let mut r = Rig::new();
        r.mic
            .load(&[10_000; 8_000], ngfxe_part_audio::MIC_RATE)
            .expect("a mono PCM");
        // the internal microphone (MicSel 3) at its first amplifier's 20 dB, its converter and the sound's on
        let on = CODEC_ON | MIC_ON | 0x0C00;
        let want = codec::mic_word(10_000, on);
        let on = Some(on);
        assert_ne!(want, 0);
        r.wr(MCU, CRCR, 0x3C00, 10);
        r.tick(100, on);
        for n in 1..=4u64 {
            let end = 100 + n * FRAME;
            r.tick(end, on);
            for k in 0..FRAME_WORDS {
                assert_eq!(r.rd(CTDB, end + 10 + k as u64), want, "frame {n}'s word {k}");
            }
        }
        // the microphone's path off, the sound's on: the frames run on, their words silence
        let end = 100 + 5 * FRAME;
        r.tick(end, Some(CODEC_ON));
        for k in 0..FRAME_WORDS {
            assert_eq!(r.rd(CTDB, end + 10 + k as u64), 0, "the path off");
        }
    }

    /// The interface runs on its clock: a recorder powers the microphone's converter some milliseconds before it, and
    /// until the clock is on no frame ends and the DSP is asked for nothing. It stops with the clock, the converter
    /// still on. The DSP's hold is as good as the MCU's bit.
    #[test]
    fn no_frame_runs_without_its_clock() {
        use ngfxe_pmic_uem::{Backend, Uem, uemek};
        let mut uem = Uem::new(Backend::Uemek, crate::TIME_BASE.step_hz()).expect("a power chip");
        uem.uemek_mut().expect("its second device").reg[uemek::CODEC_REG] |= uemek::CODEC_MIC;
        let mut ctsi = Ctsi::new();
        ctsi.attach_dsp_half(DSP);
        // the clocks' two words, the MCU's and the DSP's: the others on, this one off, then on by either
        let [off, on, held] = [(0xFFEF, 0xBFFF), (0x0010, 0), (0xFFEF, 0x4000)].map(|(mcu, dsp)| {
            ctsi.cc2 = mcu;
            ctsi.dsp_half_mut().expect("the DSP's half").cc2 = dsp;
            control(uem.codec_control(), &ctsi)
        });
        assert_eq!(
            [off, on, held].map(|c| c.map(|c| c & (CODEC_ON | MIC_ON))),
            [None, Some(MIC_ON), Some(MIC_ON)]
        );
        let mut r = Rig::new();
        r.wr(MCU, CRCR, 0x3C00, 10);
        let start = 100 + 208_000; // 8 ms
        r.tick(100, off);
        assert_eq!(r.s.due(), u64::MAX, "the converter alone");
        r.tick(start, on);
        assert_eq!((r.s.due(), r.raised.0.len()), (start + FRAME, 0));
        r.tick(start + 3 * FRAME, on);
        assert_eq!(r.raised.0.len(), 3);
        r.tick(start + 3 * FRAME + 10, off);
        assert_eq!(r.s.due(), u64::MAX, "the clock off, the converter on");
    }

    /// The host hears each way out as loud as the phone's setting of it is from the board's default: a step of the
    /// attenuator is 2 dB, and a way out the board has no default for is heard as the DSP's words come.
    #[test]
    fn the_volume_is_the_phone_s_setting_from_its_default() {
        use ngfxe_pmic_uem::level::Output;
        let at = |output, code| SoundOut {
            output,
            mic: false,
            code,
        };
        for (out, want) in [
            (at(Output::Ear, 6), 1_000),
            (at(Output::Ear, 9), 501),
            (at(Output::Ear, 3), 1_995),
            (at(Output::Hf, 9), 1_000),
        ] {
            let mut r = Rig::new();
            r.s.volume.defaults = Box::new([at(Output::Ear, 6)]);
            r.wr(MCU, CRCR, 0x3C00, 10);
            r.tick_to(100, Some(CODEC_ON), Some(out));
            for n in 1..=codec::BATCH as u64 {
                for _ in 0..FRAME_WORDS {
                    r.wr(DSP, CRDB, 1_000, 100 + n * FRAME - 600);
                }
                r.tick_to(100 + n * FRAME, Some(CODEC_ON), Some(out));
            }
            let mut heard = Vec::new();
            r.s.mixer.render(100 + 40 * FRAME, |b| heard.extend_from_slice(b));
            assert_eq!(heard.iter().filter(|&&x| x == want).count(), codec::CLIP - 2, "{out:?}");
        }
    }

    /// A sound ends with its way out: what the DSP still writes once no output leads to an ear is not heard, and never
    /// at another volume than the phone's.
    #[test]
    fn nothing_is_heard_with_no_way_out() {
        let mut r = Rig::new();
        r.s.volume.defaults = Box::new([EAR]);
        r.wr(MCU, CRCR, 0x3C00, 10);
        // 8 dB below the default, then off, the DSP writing on
        let quiet = SoundOut { code: 4, ..EAR };
        let clips = |n: u64| n * codec::BATCH as u64;
        r.tick_to(100, Some(CODEC_ON), Some(quiet));
        for n in 1..=clips(6) {
            for _ in 0..FRAME_WORDS {
                r.wr(DSP, CRDB, 1_000, 100 + n * FRAME - 600);
            }
            let out = (n <= clips(3)).then_some(quiet);
            r.tick_to(100 + n * FRAME, Some(CODEC_ON), out);
        }
        let mut heard = Vec::new();
        r.s.mixer.render(100 + clips(8) * FRAME, |b| heard.extend_from_slice(b));
        assert_eq!(
            heard.iter().map(|x| x.unsigned_abs()).max(),
            Some(398),
            "never above its volume"
        );
        let sounding = heard.iter().filter(|&&x| x != 0).count();
        assert_eq!(sounding.div_ceil(codec::CLIP), 3, "three clips of six are heard");
        let c = r.s.mixer.source_counters(r.s.source).expect("its source");
        assert_eq!((c.n_clips, c.n_late, c.n_dropped), (6, 0, 0));
    }

    /// The interface's five registers are its own in LLE mode; the keyboard's and the CBUS master's are UIF's.
    #[test]
    fn the_interface_owns_its_five_registers() {
        let owned: Vec<u32> = (0..0x42).step_by(2).filter(|&off| owns(off)).collect();
        assert_eq!(owned, [0x36, 0x38, 0x3A, 0x3C, 0x3E]);
    }
}
