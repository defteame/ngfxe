// SPDX-License-Identifier: MPL-2.0

//! A DSP's serial port ([`crate::dspsio`]) with its frames running: the voice of a chip beside the phone's own codec,
//! a Bluetooth headset's. The registers are the port's three latches; this adds what they do. A node that keeps the
//! latches alone (TIKU's for its C-DSP) is not changed by it.
//!
//! \[C:fw: the UPP_WD2's DSP program, 4.0421.4's addresses\] The port is at DSP ports `0x3800` to `0x3802`:
//!
//! | The program | Where |
//! |---|---|
//! | sets the port up: `DSPSIOSPC` = `0x0029` | `0x82DCF8` |
//! | starts it: sets `DSPSIOSPC` bits 6 and 7, clears bit 0, waits 625 instructions, writes 0 to `DSPSIODXR` | `0x82E1EE` |
//! | stops it: clears bits 6 and 7, sets bit 0 | `0x82E22E` |
//! | serves it at a frame of the codec interface, by a flag of its own for each of the two: one word from `DSPSIODRR` where it reads five from the codec interface, one to `DSPSIODXR` where it writes five there | `0x019F0F`, `0x01A113`, `0x01A234` |
//! | takes the codec interface's request alone, and acknowledges it at the handler's end whichever of the two it served | `0x82DC90`, `0x01A288` |
//!
//! So a frame is one sample each way, 8,000 a second as the codec interface's \[D: the same handler moves the same
//! speech buffers by one sample a frame\], and that interface's frames set the pace of both: the port asks the 7610's DSP
//! for nothing. `DSPSIOSPC`'s bits are the C54x serial port's: 7 and 6 the receiver and the transmitter out of reset,
//! 5 the frame sync made by the DSP, 3 a sync a frame; bit 4 clear, the clock from outside \[S: TI's C54x serial port
//! has them so\]. Bit 0 holds the port stopped \[D: its use at the start and the stop\].
//!
//! \[C:fw: TIKU's A-DSP program, the 6230's 05.50\] The same port at `0x2B80` to `0x2B82`, with one difference:
//! `DSPSIOSPC` = `0x00C8` starts it (`0x808D66`, `0x808D8B`), bit 5 clear, so the frame sync comes from the chip. It
//! stops it as above (`0x808D9E`).
//!
//! The model: a frame every 125 µs while bits 7 and 6 are set, bit 0 is clear and somebody makes the sync, the DSP by
//! bit 5 or the chip ([`PcmPort::sync`]), the first one frame after that \[S\]. At a frame's end the word in
//! `DSPSIODXR` has gone out and the chip's word is in `DSPSIODRR`; a node whose DSP hears of it raises the lines there
//! (TIKU's). The status bits of `DSPSIOSPC` keep what was written, for no code reads them \[C:fw\]. The words gone out
//! are gathered to clips of [`CLIP`] frames for the node's mixer, each with the word before it, to join them by.

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Width};
use ngfxe_emu_state::Visit;

use crate::dspsio::{DRR, DXR, DspSio, SPC};

/// The port's first DSP port \[C:fw\].
pub const PORT: u32 = 0x3800;
/// The frames, and so the samples each way, a second \[D\].
pub const RATE_HZ: u32 = 8_000;
/// `DSPSIOSPC` bit 0: the port stopped \[D\].
pub const STOPPED: u16 = 0x0001;
/// `DSPSIOSPC` bit 5: the DSP makes the frame sync; clear, the chip does \[S\].
pub const OWN_SYNC: u16 = 0x0020;
/// `DSPSIOSPC` bits 6 and 7: the transmitter and the receiver out of reset \[C:fw for the use, S for each\].
pub const RELEASED: u16 = 0x00C0;

/// The frames of a clip: 2 ms, as the codec interface's.
pub const CLIP: usize = 16;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lead3.pcm", STATE_VERSION);

/// The port with its frames.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
#[schema(prefix = "p->")]
pub struct PcmPort {
    /// Its registers.
    #[state]
    pub sio: DspSio,
    /// A frame in the node's ticks.
    #[fact("a frame of the DSP's serial port in the node's ticks")]
    frame: u64,
    /// Master ticks a node's tick (an access's time over this is its node tick).
    #[fact("master ticks a node's tick")]
    master_per_tick: u64,
    /// The chip makes a frame sync.
    #[state]
    synced: bool,
    /// The running frame's end, in the node's ticks; never while no frame runs.
    #[state]
    due: u64,
    /// Frames ended since the port started.
    #[state]
    pub frames: u64,
    /// The words gone out that no clip has taken yet, the first [`PcmPort::frames`] modulo [`CLIP`] of them.
    #[state]
    clip: [i16; CLIP],
    /// Starts of the port.
    #[state]
    pub n_starts: u64,
}

impl PcmPort {
    /// The port at reset, for a node whose DSP agent is bus master `dsp`, on ticks of `step_hz` a second, each
    /// `master_per_tick` master ticks.
    #[must_use]
    pub const fn new(dsp: MasterId, step_hz: u64, master_per_tick: u64) -> PcmPort {
        PcmPort {
            sio: DspSio::new(dsp),
            frame: step_hz / RATE_HZ as u64,
            master_per_tick,
            synced: false,
            due: u64::MAX,
            frames: 0,
            clip: [0; CLIP],
            n_starts: 0,
        }
    }

    /// Whether `DSPSIOSPC` lets the frames run.
    #[must_use]
    pub fn on(&self) -> bool {
        self.sio.latch(SPC) & (RELEASED | STOPPED) == RELEASED
    }

    /// The word the running frame carries out.
    #[must_use]
    pub fn word(&self) -> u16 {
        self.sio.latch(DXR)
    }

    /// The port of a state from before its frames were modelled, whose registers were latches with the words `latches`:
    /// it goes on from `now` as they say, a started one with a frame's begin.
    pub fn take_over(&mut self, latches: [u16; 3], now: u64) {
        self.sio.reg = latches;
        self.due = u64::MAX;
        self.follow(now);
    }

    /// Whether the chip makes a frame sync ([`PcmPort::sync`]).
    #[must_use]
    pub const fn synced(&self) -> bool {
        self.synced
    }

    /// From `now` the chip makes a frame sync, or none, as `made` says. A port whose DSP makes it is not moved.
    pub fn sync(&mut self, now: u64, made: bool) {
        if self.synced != made {
            self.synced = made;
            self.follow(now);
        }
    }

    /// The running frame's end, in the node's ticks; `u64::MAX` while no frame runs.
    #[must_use]
    pub const fn due(&self) -> u64 {
        self.due
    }

    /// Follows `DSPSIOSPC` and the chip's sync at `now`: a start begins the first frame, a stop drops the one running.
    fn follow(&mut self, now: u64) {
        let sync = self.synced || self.sio.latch(SPC) & OWN_SYNC != 0;
        match (self.on() && sync, self.due != u64::MAX) {
            (true, false) => {
                self.due = now.saturating_add(self.frame);
                self.frames = 0;
                self.clip = [0; CLIP];
                self.n_starts = self.n_starts.wrapping_add(1);
            }
            (false, true) => self.due = u64::MAX,
            _ => {}
        }
    }

    /// Ends the running frame with the chip's word `heard`; the next frame follows on. The clip the DSP's words made, once
    /// this frame's fills it, behind the last word of the clip before (0 for the first since the port's start).
    pub fn end_frame(&mut self, heard: i16) -> Option<[i16; CLIP + 1]> {
        let at = (self.frames % CLIP as u64) as usize;
        let mut clip = [self.clip[CLIP - 1]; CLIP + 1];
        self.clip[at] = self.sio.latch(DXR).cast_signed();
        self.sio.reg[(DRR >> 1) as usize] = heard.cast_unsigned();
        self.frames = self.frames.wrapping_add(1);
        self.due = self.due.saturating_add(self.frame);
        clip[1..].copy_from_slice(&self.clip);
        (at + 1 == CLIP).then_some(clip)
    }
}

impl Device for PcmPort {
    const FIDELITY: Fidelity = Fidelity {
        device: "lead3.pcm",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        Device::read(&mut self.sio, a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        Device::write(&mut self.sio, a, value, fx);
        self.follow(a.time.0 / self.master_per_tick);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Device::peek(&self.sio, off, w)
    }

    /// The registers to 0, the frames stopped; the counts stay, and what the chip does.
    fn reset(&mut self, kind: ResetKind, cx: &mut Ctx) {
        Device::reset(&mut self.sio, kind, cx);
        self.due = u64::MAX;
        self.frames = 0;
    }
}
