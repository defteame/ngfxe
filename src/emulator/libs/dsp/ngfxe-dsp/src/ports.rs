// SPDX-License-Identifier: MPL-2.0

//! The ports: everything a mailbox model reaches of the machine, each a split borrow the node lends at its call point
//! (`docs/architecture/machine.md#ports`).
//!
//! | Port | In HLE mode | In LLE mode |
//! |---|---|---|
//! | [`MdiPort`] | the API RAM read and written directly, `0x405`/`0x406` raised by the DSP side | the DSP's data view onto the API RAM store; `MdiIrq` raises |
//! | `sys_select` | the CTSI's SSSR latch's value | SSSR through the DSP's RHEA view |
//! | [`SleepPort`] | private calls into the CTSI's sleep controller | DSP-master accesses at I/O `0x801C–0x801D`, `0x8020/0x8021` |
//! | [`AirL2`] | the virtual network at layer 2 | the network's bursts (`ngfxe_um::burst::AirBurst`) through the MFI |
//! | [`VoicePort`] | the mixer's voices, driven by the HLE's synthesis; the MIDI synthesiser's own samples | PCM through the UIF's codec interface |
//! | [`MicPort`] | a host input, pinned by the replay header | the codec interface's microphone words |
//! | [`McuPeek`] | a peek of the MCU's view | the DSP's data view of banks 2–8 |
//! | `fx` | lines (`--dsp-log`) in order with the network's; the MDI edges | — |
//!
//! In HLE mode [`MdiPort`] (the API RAM, the interrupts), `sys_select`, [`SleepPort`] and [`McuPeek`] are back doors,
//! as is [`MailboxModel::dspmif_write`](crate::MailboxModel::dspmif_write), which takes these ports and reaches the
//! mixer and the network clock from inside the MCU's register access (`ngfxe-dsp-hle-mdi`'s README, *The back doors*).
//!
//! [`DspPorts`] is generic over one [`Wiring`], the node's concrete port types, so the calls are monomorphic in the
//! machine; [`DynWiring`] takes trait objects, for tests.

use ngfxe_emu_core::Effects;
pub use ngfxe_um::AirL2;

pub use crate::mdi::MdiPort;

/// Registered-event arrivals a controller sync found: SCC reaching RET `count` times (a jump spanning several matches
/// takes them a lap apart), each for `ret`.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Arrivals {
    /// How many.
    pub count: u32,
    /// The RET they arrived at.
    pub ret: u32,
}

/// What [`SleepPort::read_scc`] answers.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SccRead {
    /// The sleep-clock counter.
    pub scc: u32,
    /// Arrivals the sync before the read found.
    pub arrivals: Arrivals,
}

/// The DSP's side of the CTSI's sleep controller: calls into the controller's internals, not its registers.
///
/// Both calls sync the controller to `now` first, which may raise `0x408`/`0x407` into `fx` and would call the DSP's
/// `on_regevent` from inside the sync. A port cannot call back into the DSP it is borrowed from, so it **returns** the
/// arrivals and the DSP applies each there. The result is the same in every reachable case: the CTSI's tick has synced
/// to the same `now` earlier in the same device phase, so neither sync finds an edge.
pub trait SleepPort {
    /// Syncs to `now` and reads SCC.
    fn read_scc(&mut self, now: u64, fx: &mut Effects) -> SccRead;
    /// Syncs to `now`, then writes RET (sync first, so a match due under the old RET happens before the new value can
    /// move the comparison past it). Returns the sync's arrivals.
    fn write_ret(&mut self, now: u64, fx: &mut Effects, ret: u32) -> Arrivals;
}

/// A mixer voice's waveform: `ngfxe_part_audio::Wave`'s discriminant, passed on as it is. The HLE's tones are sines.
pub mod wave {
    /// A sine (`ngfxe_part_audio::Wave::Sine`).
    pub const SINE: u8 = 0;
}

/// What a voice plays.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Tone {
    /// Two components in milli-hertz; 0 = no such component.
    pub freq_mhz: [u32; 2],
    /// The peak amplitude of each component, Q15.
    pub level: u16,
    /// The waveform: the mixer's number for it ([`wave`]).
    pub wave: u8,
    /// A pulse's high part, in units of 1/256.
    pub duty: u8,
}

/// The mixer's voices, as a DSP model drives them. The node wraps the machine's mixer (`ngfxe_part_audio::Audio`) one
/// to one: `src` is its `SourceId(src)`, [`Tone`] its `Tone` field for field, each call its `tone`/`off`/`silence`/
/// `pcm`. The mixer orders its events by (sample, call) with a saved sequence number, so **the call order is state**.
/// The port returns no result (the wrapper drops the mixer's).
pub trait VoicePort {
    /// From tick `at`, voice `voice` of source `src` plays `t`, replacing what it played.
    fn tone(&mut self, src: u32, voice: u32, at: u64, t: &Tone);
    /// From tick `at`, the voice falls silent.
    fn off(&mut self, src: u32, voice: u32, at: u64);
    /// From tick `at`, source `src` is silent until asked for more: its sounding voices stop and changes asked for
    /// later ticks are withdrawn; what was asked for before `at` still plays. It stops a producer that asks ahead (the
    /// MIDI synthesiser, 40 ms), where a per-voice [`off`](VoicePort::off) cannot: a note asked for earlier for a later
    /// tick would start after that off and sound for good.
    fn silence(&mut self, src: u32, at: u64);
    /// From tick `at`, source `src` plays `samples` at `rate` Hz, sound the model rendered itself (the MIDI
    /// synthesiser's slices). Blocks on one source may overlap and add; one asked for a tick the mixer has already
    /// rendered is heard from its next sample (and counted late); [`silence`](VoicePort::silence) withdraws those not
    /// yet started.
    fn pcm(&mut self, src: u32, at: u64, rate: u32, samples: &[i16]);
}

/// What the microphone hears while the DSP listens: `pcm.len()` samples at 8 kHz from sample `from` of the listening —
/// a host input, pinned in the replay header.
pub trait MicPort {
    /// Fills `pcm`.
    fn read(&self, from: u32, pcm: &mut [i16]);
}

/// A peek of the MCU's view: what the HLE reads of the machine's memory (the songs in the bank the DSP shares with the
/// MCU, the audio chain's tables in the DSP image in flash from MCU `0x0100_0000`), with no counter, device or trace.
pub trait McuPeek {
    /// `out.len()` bytes at MCU address `mcu_addr`; false when the view cannot answer.
    fn peek(&self, mcu_addr: u32, out: &mut [u8]) -> bool;
}

/// A port that is never wired: every call does nothing.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NoPort;

impl SleepPort for NoPort {
    fn read_scc(&mut self, _: u64, _: &mut Effects) -> SccRead {
        SccRead::default()
    }
    fn write_ret(&mut self, _: u64, _: &mut Effects, _: u32) -> Arrivals {
        Arrivals::default()
    }
}

impl VoicePort for NoPort {
    fn tone(&mut self, _: u32, _: u32, _: u64, _: &Tone) {}
    fn off(&mut self, _: u32, _: u32, _: u64) {}
    fn silence(&mut self, _: u32, _: u64) {}
    fn pcm(&mut self, _: u32, _: u64, _: u32, _: &[i16]) {}
}

impl MicPort for NoPort {
    fn read(&self, _: u32, pcm: &mut [i16]) {
        pcm.fill(0);
    }
}

impl McuPeek for NoPort {
    fn peek(&self, _: u32, _: &mut [u8]) -> bool {
        false
    }
}

impl AirL2 for NoPort {
    fn rxlev(&self, _: u16) -> i32 {
        ngfxe_um::NOISE_DBM
    }
    fn sync(&self, _: u16) -> Option<u8> {
        None
    }
    fn clock(&mut self, _: u64) -> ngfxe_um::AirClock {
        ngfxe_um::AirClock::default()
    }
    fn dl(&mut self, _: &mut Effects, _: &ngfxe_um::UmBlock, _: &mut ngfxe_um::L2Block) -> bool {
        false
    }
    fn ul(&mut self, _: &mut Effects, _: &ngfxe_um::UmBlock, _: &ngfxe_um::L2Block) {}
    fn rach(&mut self, _: &mut Effects, _: u16, _: u32, _: u8) {}
}

/// The node's concrete port types.
pub trait Wiring {
    /// The mailbox.
    type Mdi: MdiPort + ?Sized;
    /// The CTSI's sleep controller.
    type Sleep: SleepPort + ?Sized;
    /// The radio.
    type Air: AirL2 + ?Sized;
    /// The mixer's voices.
    type Voices: VoicePort + ?Sized;
    /// The peek of the MCU's view.
    type Peek: McuPeek + ?Sized;
    /// The microphone.
    type Mic: MicPort + ?Sized;
}

/// Trait objects for every port (`+ Send`, the Send rule), living for `'a` so a borrowing port (a window over a
/// buffer) can be one; for tests.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct DynWiring<'a>(core::marker::PhantomData<&'a ()>);

impl<'a> Wiring for DynWiring<'a> {
    type Mdi = dyn MdiPort + Send + 'a;
    type Sleep = dyn SleepPort + Send + 'a;
    type Air = dyn AirL2 + Send + 'a;
    type Voices = dyn VoicePort + Send + 'a;
    type Peek = dyn McuPeek + Send + Sync + 'a;
    type Mic = dyn MicPort + Send + Sync + 'a;
}

/// Everything a mailbox model reaches, lent for one call. `None` is a port not wired (no radio under `--net off`);
/// `sys_select` `None` is no latch (the rings are taken as ready once the DSP has booted).
pub struct DspPorts<'a, W: Wiring + ?Sized> {
    /// The mailbox.
    pub mdi: &'a mut W::Mdi,
    /// The CTSI's system-select latch, as it stands.
    pub sys_select: Option<u16>,
    /// The CTSI's sleep controller.
    pub sleep: Option<&'a mut W::Sleep>,
    /// The radio.
    pub air: Option<&'a mut W::Air>,
    /// The mixer's voices.
    pub voices: Option<&'a mut W::Voices>,
    /// A peek of the MCU's view.
    pub mcu_peek: Option<&'a W::Peek>,
    /// The microphone.
    pub mic: Option<&'a W::Mic>,
    /// Lines (the run's output, in order with the network's) and the effects the ports raise.
    pub fx: &'a mut Effects,
}

impl<'a, W: Wiring + ?Sized> DspPorts<'a, W> {
    /// Ports with the mailbox and the effects alone: nothing else wired.
    pub fn bare(mdi: &'a mut W::Mdi, fx: &'a mut Effects) -> Self {
        DspPorts {
            mdi,
            sys_select: None,
            sleep: None,
            air: None,
            voices: None,
            mcu_peek: None,
            mic: None,
            fx,
        }
    }
}
