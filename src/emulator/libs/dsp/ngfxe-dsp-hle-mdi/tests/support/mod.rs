// SPDX-License-Identifier: MPL-2.0

//! The HLE's device tests' bench (`l1.rs`, `midi.rs`, `speech.rs`): the DSP's layer 1 driven through the MDI rings the
//! way the MCU drives them, level 2 (no CPU), with an event-stepped clock that runs the model at the ticks it asks for,
//! a fake CTSI sleep controller, a recording interrupt fabric, and fakes for the radio, the shared bank, the mixer and
//! the microphone.

#![allow(
    dead_code,
    unreachable_pub,
    reason = "a test module: each test file uses its own part of the bench"
)]

use ngfxe_device_bench::Recorder;
use ngfxe_dsp::DspPorts;
use ngfxe_dsp::WindowPort;
use ngfxe_dsp::ports::{AirL2, Arrivals, DynWiring, McuPeek, MicPort, SccRead, SleepPort, Tone, VoicePort};
use ngfxe_dsp_hle_mdi::HleDsp;
use ngfxe_dsp_hle_mdi::hle::SS_MDI_READY;
use ngfxe_emu_core::{Ctx, Effects};
use ngfxe_mdi::{self as mdi, MdiResult, Window, dspmif, isi};

/// The machine clock.
pub const HZ: u64 = 26_000_000;
/// Ticks per TDMA frame at HZ.
pub const TPF: u64 = 120_000;
/// Machine ticks a millisecond.
pub const MS: u64 = HZ / 1000;
/// The window's fold mask.
pub const WIN_MASK: u32 = 0x7FF;
/// The fake sleep clock: one SCC per this many machine ticks.
pub const SC_TICKS: u64 = 793;

/// A CTSI sleep controller as the DSP sees it: SCC counts one sleep clock per `SC_TICKS` machine ticks, RET is what
/// the DSP last wrote, and SCC reaching it is an event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FakeSleep {
    pub ret: u32,
    /// Tick SCC reaches RET; 0 = none.
    pub arrive_at: u64,
    pub writes: u32,
}

impl SleepPort for FakeSleep {
    fn read_scc(&mut self, now: u64, _: &mut Effects) -> SccRead {
        SccRead {
            scc: ((now / SC_TICKS) as u32) & 0xF_FFFF,
            arrivals: Arrivals::default(),
        }
    }
    fn write_ret(&mut self, now: u64, _: &mut Effects, ret: u32) -> Arrivals {
        let scc = ((now / SC_TICKS) as u32) & 0xF_FFFF;
        let mut delta = ret.wrapping_sub(scc) & 0xF_FFFF;
        if delta == 0 {
            delta = 0x10_0000; // equal is a lap away
        }
        self.ret = ret;
        self.arrive_at = (now / SC_TICKS + u64::from(delta)) * SC_TICKS;
        self.writes += 1;
        Arrivals::default()
    }
}

/// What a voice was told, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceEv {
    Tone {
        src: u32,
        voice: u32,
        at: u64,
        t: Tone,
    },
    Off {
        src: u32,
        voice: u32,
        at: u64,
    },
    /// Every voice of the source silent from `at`, what it was asked for later withdrawn.
    Silence {
        src: u32,
        at: u64,
    },
    /// A block of the synthesiser's own samples from `at`.
    Pcm {
        src: u32,
        at: u64,
        rate: u32,
        samples: Vec<i16>,
    },
}

impl VoiceEv {
    /// The event's source and tick.
    pub fn src_at(&self) -> (u32, u64) {
        match *self {
            VoiceEv::Tone { src, at, .. }
            | VoiceEv::Off { src, at, .. }
            | VoiceEv::Silence { src, at }
            | VoiceEv::Pcm { src, at, .. } => (src, at),
        }
    }
}

/// The mixer as a recorder: every call, in order; what sounds at a tick is what the last event of each voice at or
/// before it says, the mixer's order being the time and then the call — and a silence withdrawing what its source was
/// asked for earlier for a later time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecMixer {
    pub events: Vec<VoiceEv>,
}

/// What a voice sounds at a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// A tone: its first two components in mHz, its level.
    Tone([u32; 2], u16),
}

impl RecMixer {
    /// The synthesiser's stream on `src` as the mixer would sum it, its samples at `rate` from the first at or after
    /// tick `from` to the last before `to` (every block not withdrawn by a later silence, added where they overlap;
    /// a tick's sample is the first at or after it, the mixer's `sample_of`).
    pub fn stream(&self, src: u32, from: u64, to: u64, rate: u32) -> Vec<i32> {
        let sample_of = |t: u64| (t * u64::from(rate)).div_ceil(HZ);
        let first_out = sample_of(from);
        let n = sample_of(to).saturating_sub(first_out) as usize;
        let mut out = vec![0i32; n];
        for (i, e) in self.events.iter().enumerate() {
            let VoiceEv::Pcm {
                src: s, at, samples, ..
            } = e
            else {
                continue;
            };
            if *s != src {
                continue;
            }
            let withdrawn = self.events[i + 1..]
                .iter()
                .any(|x| matches!(*x, VoiceEv::Silence { src: ss, at: sat } if ss == src && sat < *at));
            if withdrawn {
                continue;
            }
            let first = sample_of(*at) as i64 - first_out as i64;
            for (k, &x) in samples.iter().enumerate() {
                let j = first + k as i64;
                if j >= 0 && (j as usize) < n {
                    out[j as usize] += i32::from(x);
                }
            }
        }
        out
    }

    /// Every voice that sounds at `t` (the last event at or before `t` of each (source, voice)).
    pub fn sounding_at(&self, t: u64) -> Vec<(u32, u32, Sound)> {
        let mut state: std::collections::BTreeMap<(u32, u32), Option<Sound>> = Default::default();
        // a silence withdraws its source's events asked for before it for a later time
        let withdrawn = |i: usize, e: &VoiceEv| {
            let (src, at) = e.src_at();
            self.events[i + 1..]
                .iter()
                .any(|s| matches!(*s, VoiceEv::Silence { src: ss, at: sat } if ss == src && sat < at))
        };
        let mut evs: Vec<_> = self
            .events
            .iter()
            .enumerate()
            .filter(|&(i, e)| !withdrawn(i, e))
            .collect();
        // the mixer orders its events by time, then by call
        evs.sort_by_key(|(i, e)| (e.src_at().1, *i));
        for (_, e) in evs {
            match *e {
                VoiceEv::Tone {
                    src,
                    voice,
                    at,
                    t: tone,
                } if at <= t => {
                    let on = tone.freq_mhz != [0, 0];
                    state.insert((src, voice), on.then_some(Sound::Tone(tone.freq_mhz, tone.level)));
                }
                VoiceEv::Off { src, voice, at } if at <= t => {
                    state.insert((src, voice), None);
                }
                VoiceEv::Silence { src, at } if at <= t => {
                    for ((s, _), x) in &mut state {
                        if *s == src {
                            *x = None;
                        }
                    }
                }
                _ => {}
            }
        }
        state
            .into_iter()
            .filter_map(|((s, v), x)| x.map(|x| (s, v, x)))
            .collect()
    }
}

impl VoicePort for RecMixer {
    fn tone(&mut self, src: u32, voice: u32, at: u64, t: &Tone) {
        self.events.push(VoiceEv::Tone { src, voice, at, t: *t });
    }
    fn off(&mut self, src: u32, voice: u32, at: u64) {
        self.events.push(VoiceEv::Off { src, voice, at });
    }
    fn silence(&mut self, src: u32, at: u64) {
        self.events.push(VoiceEv::Silence { src, at });
    }
    fn pcm(&mut self, src: u32, at: u64, rate: u32, samples: &[i16]) {
        self.events.push(VoiceEv::Pcm {
            src,
            at,
            rate,
            samples: samples.to_vec(),
        });
    }
}

/// The bank the DSP shares with the MCU: MCU `0x000C0000..0x000CFFFF`.
#[derive(Clone, Debug)]
pub struct FakeBank(pub Vec<u8>);

impl Default for FakeBank {
    fn default() -> Self {
        FakeBank(vec![0; 0x1_0000])
    }
}

impl McuPeek for FakeBank {
    fn peek(&self, a: u32, out: &mut [u8]) -> bool {
        if a < 0x000C_0000 || u64::from(a) + out.len() as u64 > 0x000D_0000 {
            return false;
        }
        let o = (a - 0x000C_0000) as usize;
        out.copy_from_slice(&self.0[o..o + out.len()]);
        true
    }
}

/// A microphone that hears a function of the sample index.
pub struct FnMic(pub fn(u32) -> i16);

impl MicPort for FnMic {
    fn read(&self, from: u32, pcm: &mut [i16]) {
        for (i, s) in pcm.iter_mut().enumerate() {
            *s = (self.0)(from + i as u32);
        }
    }
}

/// The bench: the API RAM and its window, the DSP, the system-select latch, the clock, the fakes, the lines.
pub struct Bench {
    pub ram: Vec<u8>,
    pub win: Window,
    pub dsp: Box<HleDsp>,
    cx: Ctx,
    fab: Recorder,
    /// The CTSI system-select latch.
    pub ss: u16,
    pub now: u64,
    /// The sleep controller, when attached.
    pub sleep: Option<FakeSleep>,
    pub air: Option<Box<dyn AirL2 + Send>>,
    pub mixer: Option<RecMixer>,
    pub bank: Option<FakeBank>,
    pub mic: Option<Box<dyn MicPort + Send + Sync>>,
    /// The MCU's transaction id and device byte for the next record.
    pub tid: u8,
    pub sdev: u8,
    /// Every line printed (the `--dsp-log` lines and the network's).
    pub lines: Vec<String>,
}

impl Bench {
    /// A clean window with interrupts on, a DSP not yet released; `air` its radio or none.
    pub fn fresh(air: Option<Box<dyn AirL2 + Send>>) -> Bench {
        let mut ram = vec![0u8; 0x800];
        let mut win = Window::new(WIN_MASK);
        win.reset_cursors(&mut ram);
        win.raise_irqs = true;
        Bench {
            ram,
            win,
            dsp: HleDsp::new(HZ),
            cx: Ctx::new("dsp_bench"),
            fab: Recorder::default(),
            ss: 0,
            now: 0,
            sleep: None,
            air,
            mixer: None,
            bank: None,
            mic: None,
            tid: 0,
            sdev: 0,
            lines: Vec::new(),
        }
    }

    /// The raises of `0x405` (`HW_D2MInt`) the fabric saw.
    pub fn n405(&self) -> usize {
        self.fab.raises(0x405)
    }

    /// The raises of `0x406` (`HW_M2DInt`) the fabric saw.
    pub fn n406(&self) -> usize {
        self.fab.raises(0x406)
    }

    /// A fresh fake controller at SC_TICKS machine ticks a sleep clock.
    pub fn attach_sleep(&mut self) {
        self.sleep = Some(FakeSleep::default());
        self.dsp.attach_sleep(Some((SC_TICKS, 1)));
    }

    /// Attaches the recording mixer: tones on source 0, MIDI on source 1 (the order the device test takes them).
    pub fn attach_mixer(&mut self) {
        self.mixer = Some(RecMixer::default());
        self.dsp.attach_audio(Some((0, 1)));
    }

    /// Runs `f` with the model and its ports, then drains what it raised and printed.
    pub fn with<R>(&mut self, f: impl FnOnce(&mut HleDsp, &mut DspPorts<'_, DynWiring<'_>>) -> R) -> R {
        let Bench {
            ram,
            win,
            dsp,
            cx,
            fab,
            sleep,
            air,
            mixer,
            bank,
            mic,
            ss,
            now,
            lines,
            ..
        } = self;
        let mut port = WindowPort { win, ram };
        let r = {
            let mut p = DspPorts::<DynWiring<'_>> {
                mdi: &mut port,
                sys_select: Some(*ss),
                sleep: sleep.as_mut().map(|s| s as &mut (dyn SleepPort + Send)),
                air: air.as_deref_mut().map(|a| a as &mut (dyn AirL2 + Send)),
                voices: mixer.as_mut().map(|m| m as &mut (dyn VoicePort + Send)),
                mcu_peek: bank.as_ref().map(|b| b as &(dyn McuPeek + Send + Sync)),
                mic: mic.as_deref().map(|m| m as &(dyn MicPort + Send + Sync)),
                fx: &mut cx.fx,
            };
            f(dsp, &mut p)
        };
        cx.now = *now;
        cx.drain(fab);
        cx.fx.drain_diags(|d| lines.push(d.to_string()));
        r
    }

    /// The DSP's tick at the bench's time.
    pub fn tick(&mut self) {
        let now = self.now;
        self.with(|d, p| d.tick(now, p));
    }

    /// A DSPMIF write at the bench's time.
    pub fn dspmif(&mut self, off: u32, val: u32) -> bool {
        let now = self.now;
        self.with(|d, p| d.dspmif_write(off, val, now, p))
    }

    /// Runs to `t`: the model run wherever it has work, the registered event delivered when SCC reaches RET.
    pub fn run_to(&mut self, t: u64) {
        while self.now < t {
            let mut nx = self.dsp.next_due;
            if nx <= self.now {
                nx = self.now + 1;
            }
            if let Some(sl) = self.sleep
                && sl.arrive_at != 0
                && sl.arrive_at > self.now
                && sl.arrive_at < nx
            {
                nx = sl.arrive_at;
            }
            if nx > t {
                nx = t;
            }
            self.now = nx;
            if let Some(sl) = self.sleep.as_mut()
                && sl.arrive_at != 0
                && self.now >= sl.arrive_at
            {
                sl.arrive_at = 0;
                let ret = sl.ret;
                self.dsp.regevent(ret);
            }
            self.tick();
        }
    }

    pub fn run_frames(&mut self, k: u64) {
        self.run_to(self.now + k * TPF);
    }

    /// The MCU takes one record from d2m (moves only the tail).
    pub fn mcu_read(&mut self) -> Option<Vec<u8>> {
        let mut m = [0u8; 200];
        match self.win.d2m_take(&mut self.ram, &mut m) {
            (MdiResult::Sent, n) => Some(m[..n].to_vec()),
            _ => None,
        }
    }

    /// Takes records until one with (res, msgid) comes; the others are dropped. `None` after `max_frames`.
    pub fn mcu_wait(&mut self, res: u8, msgid: u8, max_frames: u32) -> Option<Vec<u8>> {
        for _ in 0..=max_frames {
            while let Some(m) = self.mcu_read() {
                if m[3] == res && m[9] == msgid {
                    return Some(m);
                }
            }
            self.run_frames(1);
        }
        None
    }

    /// The MCU posts an ISI record, with the bench's tid, from its device byte; the machine ticks the DSP after every
    /// instruction, so the record is taken the moment it is written.
    pub fn mcu_send(&mut self, res: u8, msgid: u8, sobj: u8, pl: &[u8]) {
        let h = isi::Header {
            rdev: isi::DEV_DSP,
            sdev: self.sdev,
            res,
            robj: 0x01,
            sobj,
            tid: self.tid,
            id: msgid,
        };
        let m = isi::record(&h, pl);
        assert_eq!(self.win.m2d_send(&mut self.ram, &m), MdiResult::Sent);
        self.tick();
    }

    /// Boots: released, the rings ready, 200 ms on, the announcement taken.
    pub fn boot(&mut self) {
        assert!(self.dspmif(dspmif::CTRL1, u32::from(dspmif::START)));
        self.ss = SS_MDI_READY;
        self.run_to(self.now + 200 * 26_000);
        let m = self.mcu_read().expect("the announcement");
        assert!(m.len() == 10 && m[3] == 0xDA && m[9] == 0x01);
    }

    /// A CHANNEL_CONFIGURE as PH lays it out, confirmed with its toggle.
    #[allow(clippy::too_many_arguments, reason = "a CHANNEL_CONFIGURE, field by field")]
    pub fn configure(&mut self, typ: u8, lc: u8, b3: u8, tn: u8, qb: u16, b16: u8, off: u32, toggle: bool) {
        let mut c = [0u8; 50];
        c[0] = 0x04;
        c[1] = 13;
        c[2] = 5;
        c[3] = b3;
        c[4] = (qb >> 8) as u8;
        c[5] = qb as u8;
        c[6] = tn;
        c[7] = typ;
        c[8] = lc;
        c[10] = 0;
        c[11] = 62;
        c[12] = if toggle { 0x40 } else { 0x00 };
        c[16] = b16;
        c[17] = (off >> 16) as u8;
        c[18] = (off >> 8) as u8;
        c[19] = off as u8;
        self.mcu_send(0xF0, 0x02, 0x03, &c);
        let m = self.mcu_wait(0xF0, 0x89, 4).expect("CHANNEL_CHANGED_CNF");
        assert_eq!(m.len(), 11);
        assert_eq!(m[10], u8::from(toggle));
    }

    /// Writes the MCU's zeroing of the four cursors (`hw_mdi_reset`).
    pub fn reset_cursors(&mut self) {
        self.win.reset_cursors(&mut self.ram);
    }

    /// The model's `dsp` section, saved.
    pub fn save(&mut self) -> Vec<u8> {
        ngfxe_emu_state::save("dsp", &mut *self.dsp).expect("the dsp section saves")
    }

    /// The state round trip for the model: saved, loaded into a twin built the same way (its facts agree), the twin
    /// saved again — the load consumes the section exactly and the two streams are byte-identical.
    pub fn roundtrip(&mut self) {
        let a = self.save();
        let mut twin = HleDsp::new(HZ);
        let w = self.dsp.sleep_wiring();
        twin.attach_sleep(w.attached.then_some((w.sc_ticks_num, w.sc_ticks_den)));
        if self.mixer.is_some() {
            twin.attach_audio(Some((0, 1)));
        }
        ngfxe_emu_state::load("dsp", &mut *twin, &a).expect("the dsp section loads into a twin");
        let b = ngfxe_emu_state::save("dsp", &mut *twin).expect("the twin saves");
        assert_eq!(
            a.len(),
            b.len(),
            "the twin saves {} bytes, the model {}",
            b.len(),
            a.len()
        );
        let at = a.iter().zip(&b).position(|(x, y)| x != y);
        assert_eq!(at, None, "the twin saves differently from byte {at:?}");
    }

    /// A frame number from `m` at `at` (u24 BE).
    pub fn fn24(m: &[u8], at: usize) -> u32 {
        u32::from(m[at]) << 16 | u32::from(m[at + 1]) << 8 | u32::from(m[at + 2])
    }

    /// Writes a cell of the window.
    pub fn wr16(&mut self, addr: u32, v: u16) {
        mdi::wr16(&mut self.ram, WIN_MASK, addr, v);
    }
}
