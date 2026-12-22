// SPDX-License-Identifier: MPL-2.0

//! The CTSI's TDMA timing engine and the sleep controller's timing capture and load, in LLE mode only: the frame
//! schedule the DSP's registered events ride on. The engine lives in the DSP half ([`super::dsp::DspHalf`]), which HLE
//! mode never attaches, so HLE mode gains no due time.
//!
//! The rules are read from the DSP code the six builds reach (`ngfxe-isa-c55x` over `ngfxe-fw-mcu::dsp`'s program
//! view), joined to the ports by `o = 2p` and to the sources by Nokia's `hw_irq_ids`. Addresses are RH-20 04.08's; the
//! RM-37 builds have the same routines at their own addresses.
//!
//! The quarter bit: `CTSIFTC` counts one every `CTSIPSFTCWCR + 1` system clocks \[D: the register list's reset and the
//! DSP's timing initialisation (04.08 `0x84BAC3`) both give 12, and 13 MHz / 12 is GSM's quarter-bit rate, 45.010\].
//! At the CTSI's 13 MHz system clock (`Ctsi::sys_hz`) a quarter bit is 24 machine ticks.
//!
//! The frame: FTC counts `0..=CTSIFTCLR` and wraps to 0; each wrap steps `CTSIFC`, which counts `0..=CTSIFCLR` and
//! wraps \[D: the initialisation sets FTCLR to a TDMA frame's quarter bits less one (45.002's 1,250 bits) and FCLR to
//! the register list's reset; the DSP's frame arithmetic is modulo `FCLR + 1` wherever it adds to FC (`0x420EC8`,
//! `0x42111C`, `0x4211EF`); it stretches or shortens one frame by writing FTCLR (`0x849820`, the GSM timing adjustment)
//! and loads FTC directly (`0x853D3E`)\]. A counter above its limit (FTCLR written below FTC) runs on to `0xFFFF` and
//! rolls over to 0 without a wrap \[S\]. Writing FTC or FC loads it; the prescaler keeps its phase \[S\].
//!
//! The compares: a compare register matches once per pass, at the quarter-bit edge where FTC becomes its value; a
//! value FTC cannot reach never matches \[D: the DSP arms a compare with a time inside the frame and disarms it with a
//! value past the limit once it has fired (v10 `0x01DC15`, `0x01DC3D`, `0x01DC65`; the FTC handler `0x01F3BF`)\]. The
//! ten FTC interrupts:
//!
//! | Register | Source (IIDR7 bit) | Evidence |
//! |---|---|---|
//! | `CTSIGPFTCITR0..8` | `HW_GenFTCInt0..8` (`0x443..0x43B`, bits 0–8) | v10 dispatches on bits 0–3 and re-arms or disarms `GPFTCITR1..3` \[C\]; the idle wait `0x42976B` arms `GPFTCITR1` some quarter bits ahead and idles until v10's bit-1 path sets its flag \[C\]; `0x4396B4` arms `GPFTCITR0` at the frame's start and unmasks bit 0 \[C\] |
//! | `CTSIFTCITR` | `HW_FTCInt` (`0x439`, bit 10) | v10's bit-10 path calls `0x01F288`, which re-arms FTCITR from a per-frame list or disarms it \[C\]; the main loop's frame wait `0x429418` arms it and idles until that path's flag \[C\] |
//! | `CTSINMFTCITR` | `HW_NonMaskableFTCInt` (`0x438`, bit 11) | written only disarmed \[C\]; v10 leaves bit 11 unmasked and no live handler takes it \[C\] |
//!
//! Two compares count frames: `CTSIFCITR` raises `HW_FrameCounterInt` (`0x43A`, bit 9) and `CTSIFC2ITR` `HW_FC2Int`
//! (`0x436`, bit 13) at the wrap where FC becomes their value \[S: the names; FCITR is armed with a frame number modulo
//! `FCLR + 1` beside FTCITR, `0x420ED5`\]. `HW_SleepInt` (`0x420`, IIDR5 bit 8) is the two together: FTC becoming
//! `FTCITR` in the frame `FCITR` names \[D: the deep sleep `0x420D94` arms FCITR with its target frame and FTCITR with a
//! time in it, masks every group-7 source and leaves `HW_SleepInt` unmasked; v9's bit-8 path `0x4219CB` acknowledges
//! IIDR7 bits 9 and 10 with it\]. `CTSISCSBFTCR` is one more FTC compare, the only source of the DSP-only IIDR6 bit 1
//! \[D: v13's bit-1 path `0x01DD21` acknowledges it, sends the next RF-bus command to the serial unit and re-arms
//! SCSBFTCR with that command's time; the FTC handler moves a time parked past the frame into it, `0x01F358`\].
//!
//! The strobes \[S: the names\]: `CTSITTR`/`CTSITSTR` open and close the TX window \[D: `0x429C56` writes TSTR as TTR
//! plus a length\], `CTSIRTR` opens the RX window \[D: the MFI's RX-FSM path in v7 moves it by one timeslot, 625
//! quarter bits\], and the GenIO strobes A and B, the PA bias and the MFI's TX and RX clocks are on/off pairs;
//! `CTSITASTR` is a pulse \[U\]. They raise nothing: they are the engine's outputs ([`Tdma::lines`], [`Tdma::pulses`])
//! for the MFI and RF models, each edge due exactly at its compare. `CTSIDSTR` and `CTSIHRFTCLR` stay latches \[U:
//! written only at the initialisation\].
//!
//! The sleep controller's timing (LLE mode's SCC and RET, `super::Ctsi::scc_advance_lle`):
//!
//! - SCC restarts after each registered event, so arrivals are `RET + 1` sleep-clock edges apart \[D: the DSP writes
//!   RET as a count from the last event: the calibration's second capture with RET the window less one (`0x4219BB`,
//!   turned into system clocks per 2¹⁶ sleep clocks at `0x4212BE`), the deep sleep's distance to its target less the
//!   wake-up time (`0x420E62`), the early wake's lower bound of the wake-up time (`0x4210E4`). None of these works on a
//!   free-running counter; the MCU reads RET − SCC as the time to the next event, true either way\].
//! - Each event captures the timing: `CTSISFTCCR`, `CTSIFTCCR` and `CTSIFCCR` read the prescaler, FTC and FC as the
//!   event found them, and `HW_LatchTimingInt` (`0x41E`, IIDR5 bit 10) is raised \[D: the DSP arms the latch
//!   interrupt, sets RET a few sleep clocks ahead and reads the three in v9's bit-10 path `0x421925`. The prescaler
//!   read is the phase three system clocks ahead: the DSP adds 9 modulo 12 (`0x421979`) before counting system clocks
//!   as `12 × FTC + phase`\].
//! - A load, armed by writing the three, happens `CTSISETR + 1` sleep-clock edges after the next event: FTC, FC and
//!   the prescaler take the written timing and `HW_LoadTimingInt` (`0x41D`, IIDR5 bit 11) is raised \[D: the deep sleep
//!   programs RET = D − SETR − 2 and the load for D sleep clocks after the capture (`0x420E62`, `0x421171`), the early
//!   wake RET = r and the load for r + SETR + 2 (`0x4210E4`); both hold only with a load `SETR + 1` edges after an
//!   event `RET + 1` after the last\]. The written values are the DSP's prediction: the position four system clocks
//!   after the load's edge, FTC one ahead and the prescaler two ahead \[S: the only reading under which an exact
//!   prediction (`0x421171`) lands on the running timing. The engine runs on through a deep sleep here, so a load moves
//!   the timing only by the prediction's error, which [`Tdma::load_skew`] reports\].
//! - A write of RET disarms a load not yet triggered ([`Tdma::ret_written`]) \[D: the firmware arms a load only right
//!   after writing RET, in the deep sleep (RM-37 03.10 `0x424B73`, then `0x424B81`; RH-20 04.08 `0x420E69`, then
//!   `0x420E70`) and the early wake (03.10 `0x4248BE`, `0x4248C5`; 04.08 `0x421103`, `0x421111`) \[C: the load
//!   writer's only callers\]. It writes RET alone where it abandons a sleep it armed (03.10 `0x424AE4`: the heartbeat's
//!   2¹⁶ back, the sleep's compares disarmed) and where it captures the timing. A load left armed past an abandoned
//!   sleep lands at the next heartbeat with the stale prediction; on RM-37 03.10's `sms-out` that moved the frame count
//!   338 frames back in dedicated mode, and the phone lost its channel\].
//!
//! Limits: the system clock does not stop in a deep sleep, so the engine, like the call timer, keeps counting (its
//! known-limitations row, `ngfxe-ip-upp::ctsi`). SCFMR/SCFMTR are not modelled: no reached code of the six builds reads
//! or writes them \[C\]; the DSP measures the sleep clock with the captures above (the `F2/03 → F2/04` exchange).

use ngfxe_emu_core::{Access, Effects};
use ngfxe_emu_state::Visit;

use super::{Ctsi, NREGS};
use crate::clock::{self, mul_fits};

// --- the registers ---------------------------------------------------------------------------------------------------

/// `CTSISCSBFTCR`: the serial unit's burst compare (the DSP-only IIDR6 bit 1).
pub const SCSBFTCR: u32 = 0x048;
/// `CTSITTR`: the TX window opens.
pub const TTR: u32 = 0x0B2;
/// `CTSITSTR`: the TX window closes.
pub const TSTR: u32 = 0x0B4;
/// `CTSIRTR`: the RX window opens.
pub const RTR: u32 = 0x0B6;
/// `CTSIGIOOFFTRA`.
pub const GIOOFFTRA: u32 = 0x0BC;
/// `CTSIGIOONTRB`.
pub const GIOONTRB: u32 = 0x0BE;
/// `CTSIGIOOFFTRB`.
pub const GIOOFFTRB: u32 = 0x0C0;
/// `CTSIGPFTCITR<k>` (`k` 0..=8).
#[must_use]
pub const fn gpftcitr(k: u32) -> u32 {
    0x0C2 + 2 * k
}
/// `CTSINMFTCITR`.
pub const NMFTCITR: u32 = 0x0D4;
/// `CTSIPABONTR`.
pub const PABONTR: u32 = 0x0D6;
/// `CTSIPABOFFTR`.
pub const PABOFFTR: u32 = 0x0D8;
/// `CTSIMFICLKONTXTR`.
pub const MFICLKONTXTR: u32 = 0x0DA;
/// `CTSIMFICLKOFFTXTR`.
pub const MFICLKOFFTXTR: u32 = 0x0DC;
/// `CTSIMFICLKONRXTR`.
pub const MFICLKONRXTR: u32 = 0x0DE;
/// `CTSIMFICLKOFFRXTR`.
pub const MFICLKOFFRXTR: u32 = 0x0E0;
/// `CTSIFTC`: the frame-timing counter.
pub const FTC: u32 = 0x0E4;
/// `CTSIFTCLR`: its limit.
pub const FTCLR: u32 = 0x0E6;
/// `CTSIFTCITR`: its interrupt time.
pub const FTCITR: u32 = 0x0E8;
/// `CTSIFC`: the frame counter.
pub const FC: u32 = 0x0EA;
/// `CTSIFCLR`: its limit.
pub const FCLR: u32 = 0x0EC;
/// `CTSIFCITR`: its interrupt frame.
pub const FCITR: u32 = 0x0EE;
/// `CTSIPSFTCWCR`: the quarter bit's system clocks, less one.
pub const PSFTCWCR: u32 = 0x0F0;
/// `CTSISFTCCR`: the prescaler's capture and load.
pub const SFTCCR: u32 = 0x0F2;
/// `CTSIFTCCR`: FTC's capture and load.
pub const FTCCR: u32 = 0x0F4;
/// `CTSIFCCR`: FC's capture and load.
pub const FCCR: u32 = 0x0F6;
/// `CTSISETR`: the sleep-clock edges from a registered event to its load, less one.
pub const SETR: u32 = 0x0FA;
/// `CTSIGIOONTRA`.
pub const GIOONTRA: u32 = 0x0FC;
/// `CTSITASTR`.
pub const TASTR: u32 = 0x11C;
/// `CTSIFC2ITR`.
pub const FC2ITR: u32 = 0x11E;

// --- the sources -----------------------------------------------------------------------------------------------------

/// `HW_GenFTCInt<k>`: IIDR7 bit `k`, id `0x443 − k` (`hw_irq_ids` 67 − k).
#[must_use]
const fn irq_gen_ftc(k: u32) -> u32 {
    0x443 - k
}
/// `HW_NonMaskableFTCInt` (IIDR7 bit 11).
pub const IRQ_NM_FTC: u32 = 0x438;
/// `HW_FTCInt` (IIDR7 bit 10).
pub const IRQ_FTC: u32 = 0x439;
/// `HW_FrameCounterInt` (IIDR7 bit 9).
pub const IRQ_FRAME_COUNTER: u32 = 0x43A;
/// `HW_FC2Int` (IIDR7 bit 13).
pub const IRQ_FC2: u32 = 0x436;
/// `HW_SleepInt` (IIDR5 bit 8).
pub const IRQ_SLEEP: u32 = 0x420;
/// `HW_LatchTimingInt` (IIDR5 bit 10).
pub const IRQ_LATCH_TIMING: u32 = 0x41E;
/// `HW_LoadTimingInt` (IIDR5 bit 11).
pub const IRQ_LOAD_TIMING: u32 = 0x41D;
/// The group of the DSP-only source SCSBFTCR raises: group 5 (IIDR6), bit 1. No MCU source table holds it
/// (`super::src_lookup` skips it), so it has no id and is set in the pending latch directly.
pub const SCSB_GROUP: usize = 5;
/// Its bit.
pub const SCSB_BIT: u16 = 1 << 1;

/// The engine's raises, one bit each (the order of [`Raised::ids`]).
const SOURCES: [u32; 17] = [
    irq_gen_ftc(0),
    irq_gen_ftc(1),
    irq_gen_ftc(2),
    irq_gen_ftc(3),
    irq_gen_ftc(4),
    irq_gen_ftc(5),
    irq_gen_ftc(6),
    irq_gen_ftc(7),
    irq_gen_ftc(8),
    IRQ_NM_FTC,
    IRQ_FTC,
    IRQ_FRAME_COUNTER,
    IRQ_FC2,
    IRQ_SLEEP,
    IRQ_LATCH_TIMING,
    IRQ_LOAD_TIMING,
    0, // the DSP-only SCSBFTCR source: no id
];

const S_FTC: u32 = 10;
const S_FC: u32 = 11;
const S_FC2: u32 = 12;
const S_SLEEP: u32 = 13;
const S_LATCH: u32 = 14;
const S_LOAD: u32 = 15;
const S_SCSB: u32 = 16;

/// What a sync raised: the ids the fabric delivers, and the DSP-only bit the CTSI sets itself.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Raised(u32);

impl Raised {
    fn add(&mut self, s: u32) {
        self.0 |= 1 << s;
    }

    /// Nothing raised.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The source ids raised, each once, in the engine's source order (the DSP-only source left out).
    pub fn ids(self) -> impl Iterator<Item = u32> {
        (0..S_SCSB)
            .filter(move |&s| self.0 & (1 << s) != 0)
            .filter_map(|s| SOURCES.get(s as usize).copied())
    }

    /// Whether the DSP-only SCSBFTCR source was raised.
    #[must_use]
    pub const fn scsb(self) -> bool {
        self.0 & (1 << S_SCSB) != 0
    }
}

// --- the channels ----------------------------------------------------------------------------------------------------

/// What a compare's match does.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Act {
    /// Raises a source (an index into the engine's sources).
    Raise(u8),
    /// Drives an output line high.
    On(u8),
    /// Drives it low.
    Off(u8),
    /// Counts a pulse.
    Pulse(u8),
}

/// One compare on FTC.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Chan {
    /// The register.
    pub off: u16,
    /// What its match does.
    pub act: Act,
}

/// The TX window (TTR on, TSTR off).
pub const LINE_TX: u8 = 0;
/// GenIO strobe A.
pub const LINE_GIO_A: u8 = 1;
/// GenIO strobe B.
pub const LINE_GIO_B: u8 = 2;
/// The PA bias.
pub const LINE_PA_BIAS: u8 = 3;
/// The MFI's TX clock.
pub const LINE_MFI_TX: u8 = 4;
/// The MFI's RX clock.
pub const LINE_MFI_RX: u8 = 5;
/// An RX window opens (RTR).
pub const PULSE_RX: u8 = 0;
/// TASTR's match.
pub const PULSE_TAS: u8 = 1;

const fn ch(off: u32, act: Act) -> Chan {
    Chan { off: off as u16, act }
}

/// The engine's compares on FTC, in the order a single edge applies them (a line switched on and off at one edge
/// ends off).
pub const CHANNELS: [Chan; 26] = [
    ch(gpftcitr(0), Act::Raise(0)),
    ch(gpftcitr(1), Act::Raise(1)),
    ch(gpftcitr(2), Act::Raise(2)),
    ch(gpftcitr(3), Act::Raise(3)),
    ch(gpftcitr(4), Act::Raise(4)),
    ch(gpftcitr(5), Act::Raise(5)),
    ch(gpftcitr(6), Act::Raise(6)),
    ch(gpftcitr(7), Act::Raise(7)),
    ch(gpftcitr(8), Act::Raise(8)),
    ch(NMFTCITR, Act::Raise(9)),
    ch(FTCITR, Act::Raise(S_FTC as u8)),
    ch(SCSBFTCR, Act::Raise(S_SCSB as u8)),
    ch(RTR, Act::Pulse(PULSE_RX)),
    ch(TASTR, Act::Pulse(PULSE_TAS)),
    ch(TTR, Act::On(LINE_TX)),
    ch(GIOONTRA, Act::On(LINE_GIO_A)),
    ch(GIOONTRB, Act::On(LINE_GIO_B)),
    ch(PABONTR, Act::On(LINE_PA_BIAS)),
    ch(MFICLKONTXTR, Act::On(LINE_MFI_TX)),
    ch(MFICLKONRXTR, Act::On(LINE_MFI_RX)),
    ch(TSTR, Act::Off(LINE_TX)),
    ch(GIOOFFTRA, Act::Off(LINE_GIO_A)),
    ch(GIOOFFTRB, Act::Off(LINE_GIO_B)),
    ch(PABOFFTR, Act::Off(LINE_PA_BIAS)),
    ch(MFICLKOFFTXTR, Act::Off(LINE_MFI_TX)),
    ch(MFICLKOFFRXTR, Act::Off(LINE_MFI_RX)),
];

/// Index of the SCU's scheduled serial compare in the timing engine's hit counters.
const SCSB_COMPARE: usize = 11;

const _: () = assert!(CHANNELS[SCSB_COMPARE].off as u32 == SCSBFTCR);

/// The compares on FC: the register and the source it raises.
pub const FC_CHANNELS: [(u16, u8); 2] = [(FCITR as u16, S_FC as u8), (FC2ITR as u16, S_FC2 as u8)];

/// Whether the engine owns the register at `off` (its timing, not only its storage): its counters, their limits and
/// captures, the prescaler, the load's delay and every compare ([`CHANNELS`], [`FC_CHANNELS`]). `CTSIDSTR` and
/// `CTSIHRFTCLR`, in the same range, stay latches ([`super::dsp::DSTR`], [`super::dsp::HRFTCLR`]). Keep it a plain
/// match: the node's quiet ports ask it on every DSP access of the block.
#[must_use]
pub const fn owns(off: u32) -> bool {
    off & 1 == 0
        && matches!(
            off,
            SCSBFTCR | TTR..=RTR | GIOOFFTRA..=MFICLKOFFRXTR | FTC..=FCCR | SETR | GIOONTRA | TASTR | FC2ITR
        )
}

// --- the conventions of the capture and the load --------------------------------------------------------------------

/// A capture reads the prescaler this many system clocks ahead of FTC's phase \[D\].
pub const CAPTURE_LEAD: u64 = 3;
/// A load is the position this many system clocks after its sleep-clock edge \[S\].
pub const LOAD_LEAD: i64 = 4;
/// ...with FTC one ahead \[S\]...
pub const LOAD_FTC_AHEAD: i64 = 1;
/// ...and the prescaler two ahead \[S\].
pub const LOAD_PHASE_AHEAD: i64 = 2;

// --- the state -------------------------------------------------------------------------------------------------------

const fn slot(off: u32) -> usize {
    (off >> 1) as usize
}

/// The machine tick of the next match, once found. Two engines are equal whatever each of them has found.
#[derive(Copy, Clone, Debug)]
struct Found(Option<u64>);

impl PartialEq for Found {
    fn eq(&self, _: &Found) -> bool {
        true
    }
}

impl Eq for Found {}

/// The TDMA timing engine's running state. Its registers' values live in the DSP half's latches, which every operation
/// reads. Part of the DSP half's section (`upp.ctsi.dsp`).
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub struct Tdma {
    /// The machine clock the schedule counts in, Hz (0: not started; it starts at the CTSI's epoch on first use).
    #[state]
    pub clk_m: u64,
    /// The system clock, Hz.
    #[state]
    pub clk_s: u64,
    /// The quarter bit in system clocks, as the schedule runs (`CTSIPSFTCWCR + 1` since its last write).
    #[state]
    pub qb_sys: u16,
    /// The schedule's epoch: the machine tick of quarter-bit edge 0.
    #[state]
    pub t0: u64,
    /// Quarter-bit edges taken since the epoch.
    #[state]
    pub edges: u64,
    /// `CTSIFTC` after the last edge taken.
    #[state]
    pub ftc: u16,
    /// `CTSIFC` after the last edge taken.
    #[state]
    pub fc: u16,
    /// What the last registered event captured: the prescaler, FTC, FC.
    #[state]
    pub cap: [u16; 3],
    /// The load registers written since the last registered event: its arrival arms the load.
    #[state]
    pub load_armed: bool,
    /// Sleep-clock edges until an armed load (0: none pending).
    #[state]
    pub load_in: u32,
    /// The sleep-clock counter restarts at its next edge (an arrival just happened).
    #[state]
    pub scc_restart: bool,
    /// The output lines, a bit per line ([`LINE_TX`] … [`LINE_MFI_RX`]).
    #[state]
    pub lines: u8,
    /// Output-line rising edges, per line.
    #[state]
    pub rises: [u32; 6],
    /// Pulses: RX windows opened, TASTR's matches.
    #[state]
    pub pulses: [u32; 2],
    /// Matches per FTC compare ([`CHANNELS`]).
    #[state]
    pub hits: [u32; 26],
    /// Matches per FC compare ([`FC_CHANNELS`]).
    #[state]
    pub fc_hits: [u32; 2],
    /// `HW_SleepInt` raises.
    #[state]
    pub n_sleep: u32,
    /// FTC's wraps (frames).
    #[state]
    pub n_frames: u64,
    /// Captures (registered events).
    #[state]
    pub n_captures: u32,
    /// Loads.
    #[state]
    pub n_loads: u32,
    /// The last load's distance from the running timing, in system clocks (what the DSP's prediction missed by).
    #[state]
    pub load_skew: i32,
    /// What [`Tdma::due`] answers, found at the last match, write or load: an edge without a match leaves the next one
    /// at its tick. Forgotten where the registers or the counters may change otherwise ([`Tdma::forget_due`]).
    #[skip(derived)]
    next: Found,
}

impl Default for Tdma {
    fn default() -> Self {
        Tdma::ZEROED
    }
}

impl Tdma {
    /// Not started (the DSP half's reset).
    pub const ZEROED: Tdma = Tdma {
        clk_m: 0,
        clk_s: 0,
        qb_sys: 0,
        t0: 0,
        edges: 0,
        ftc: 0,
        fc: 0,
        cap: [0; 3],
        load_armed: false,
        load_in: 0,
        scc_restart: false,
        lines: 0,
        rises: [0; 6],
        pulses: [0; 2],
        hits: [0; 26],
        fc_hits: [0; 2],
        n_sleep: 0,
        n_frames: 0,
        n_captures: 0,
        n_loads: 0,
        load_skew: 0,
        next: Found(None),
    };

    /// Whether the engine has started.
    #[must_use]
    pub const fn started(&self) -> bool {
        self.clk_s != 0
    }

    /// Starts the engine at machine tick `t0` on the clocks `machine_hz` (0: the tick is a system clock, as the CTSI's
    /// call timer reads it) and `sys_hz`, its counters and quarter bit from the registers (their reset values).
    pub fn start(&mut self, regs: &[u16; NREGS as usize], t0: u64, machine_hz: u64, sys_hz: u32) {
        let s = u64::from(sys_hz.max(1));
        self.clk_s = s;
        self.clk_m = if machine_hz == 0 { s } else { machine_hz };
        self.qb_sys = regs[slot(PSFTCWCR)].wrapping_add(1).max(1);
        self.t0 = t0;
        self.edges = 0;
        self.ftc = regs[slot(FTC)];
        self.fc = regs[slot(FC)];
        self.forget_due();
    }

    // --- the schedule ------------------------------------------------------------------------------------------------

    /// Machine ticks per quarter bit, times the system clock: the edge period's numerator over `clk_s`.
    fn per_edge(&self) -> u128 {
        u128::from(self.qb_sys) * u128::from(self.clk_m)
    }

    /// The machine tick of quarter-bit edge `k` since the epoch: `t0 + ceil(k · qb · clk_m / clk_s)`. It uses 64 bits
    /// whenever the product fits, the same number as the 128-bit division without its library call, because the
    /// engine's due is asked at every device phase.
    #[must_use]
    pub fn edge_at(&self, k: u64) -> u64 {
        let s = self.clk_s.max(1);
        let per = mul_fits(u64::from(self.qb_sys), self.clk_m);
        if let Some(p) = per.and_then(|p| mul_fits(k, p)) {
            return self.t0.saturating_add(p.div_ceil(s));
        }
        let t = (u128::from(k) * self.per_edge()).div_ceil(u128::from(s));
        self.t0.saturating_add(u64::try_from(t).unwrap_or(u64::MAX))
    }

    /// The edges at or before machine tick `now`, in 64 bits whenever they fit (as [`Tdma::edge_at`]).
    #[must_use]
    pub fn edges_by(&self, now: u64) -> u64 {
        if now <= self.t0 || self.per_edge() == 0 {
            return 0;
        }
        if let (Some(n), Some(p)) = (
            mul_fits(now - self.t0, self.clk_s),
            mul_fits(u64::from(self.qb_sys), self.clk_m),
        ) {
            return n / p;
        }
        let n = u128::from(now - self.t0) * u128::from(self.clk_s) / self.per_edge();
        u64::try_from(n).unwrap_or(u64::MAX)
    }

    /// The system clocks since the last edge taken, at machine tick `t` (at or after it).
    #[must_use]
    pub fn phase(&self, t: u64) -> u64 {
        if t <= self.t0 {
            return 0;
        }
        let sys = u128::from(t - self.t0) * u128::from(self.clk_s) / u128::from(self.clk_m.max(1));
        let done = u128::from(self.edges) * u128::from(self.qb_sys);
        let e = u64::try_from(sys.saturating_sub(done)).unwrap_or(0);
        e.min(u64::from(self.qb_sys).saturating_sub(1))
    }

    /// Re-anchors the schedule at the last edge taken (the quarter bit or a clock changes from here).
    fn rebase(&mut self) {
        self.t0 = self.edge_at(self.edges);
        self.edges = 0;
        self.forget_due();
    }

    /// A new machine clock (the CTSI's `set_clock`): the edges taken keep their times.
    pub fn set_clocks(&mut self, machine_hz: u64, sys_hz: u32) {
        if !self.started() {
            return;
        }
        self.rebase();
        self.clk_s = u64::from(sys_hz.max(1));
        self.clk_m = if machine_hz == 0 { self.clk_s } else { machine_hz };
    }

    // --- the counters ------------------------------------------------------------------------------------------------

    /// One edge: FTC steps (or wraps at its limit, stepping FC). Whether it wrapped.
    fn step(&mut self, regs: &[u16; NREGS as usize]) -> bool {
        if self.ftc == regs[slot(FTCLR)] {
            self.ftc = 0;
            self.fc = if self.fc == regs[slot(FCLR)] {
                0
            } else {
                self.fc.wrapping_add(1)
            };
            self.n_frames = self.n_frames.wrapping_add(1);
            true
        } else {
            self.ftc = self.ftc.wrapping_add(1);
            false
        }
    }

    /// `n` edges with no compare among them, in closed form.
    fn advance(&mut self, regs: &[u16; NREGS as usize], mut n: u64) {
        let l = u64::from(regs[slot(FTCLR)]);
        while n != 0 {
            let f = u64::from(self.ftc);
            if f > l {
                // above the limit: on to 0xFFFF, then 0 with no wrap
                let to_zero = 0x1_0000 - f;
                if n < to_zero {
                    self.ftc = (f + n) as u16;
                    return;
                }
                n -= to_zero;
                self.ftc = 0;
                continue;
            }
            let to_wrap = l - f + 1;
            if n < to_wrap {
                self.ftc = (f + n) as u16;
                return;
            }
            n -= to_wrap;
            let frames = 1 + n / (l + 1);
            self.ftc = (n % (l + 1)) as u16;
            self.advance_fc(regs, frames);
            self.n_frames = self.n_frames.wrapping_add(frames);
            return;
        }
    }

    /// FC stepped `w` times.
    fn advance_fc(&mut self, regs: &[u16; NREGS as usize], mut w: u64) {
        let m = u64::from(regs[slot(FCLR)]);
        while w != 0 {
            let g = u64::from(self.fc);
            if g > m {
                let to_zero = 0x1_0000 - g;
                if w < to_zero {
                    self.fc = (g + w) as u16;
                    return;
                }
                w -= to_zero;
                self.fc = 0;
                continue;
            }
            let to_wrap = m - g + 1;
            if w < to_wrap {
                self.fc = (g + w) as u16;
                return;
            }
            w -= to_wrap;
            self.fc = (w % (m + 1)) as u16;
            return;
        }
    }

    /// The edges until FTC becomes `c` (at least 1), or `None` when it never does.
    #[must_use]
    pub fn until_ftc(&self, regs: &[u16; NREGS as usize], c: u16) -> Option<u64> {
        let (f, l, c) = (u64::from(self.ftc), u64::from(regs[slot(FTCLR)]), u64::from(c));
        if f <= l {
            if c > l {
                return None;
            }
            return Some(if c > f { c - f } else { l - f + 1 + c });
        }
        if c > f {
            Some(c - f)
        } else if c <= l {
            Some(0x1_0000 - f + c)
        } else {
            None
        }
    }

    /// The edges until the wrap at which FC becomes `c`, or `None` when it never does.
    #[must_use]
    fn until_fc(&self, regs: &[u16; NREGS as usize], c: u16) -> Option<u64> {
        let (f, l) = (u64::from(self.ftc), u64::from(regs[slot(FTCLR)]));
        let first = if f <= l { l - f + 1 } else { 0x1_0000 - f + l + 1 };
        let (g, m, c) = (u64::from(self.fc), u64::from(regs[slot(FCLR)]), u64::from(c));
        let w = if g <= m {
            if c > m {
                return None;
            }
            if c > g { c - g } else { m - g + 1 + c }
        } else if c > g {
            c - g
        } else if c <= m {
            0x1_0000 - g + c
        } else {
            return None;
        };
        Some(first + (w - 1) * (l + 1))
    }

    /// The edges until the next edge at which anything matches.
    #[must_use]
    pub fn next_event(&self, regs: &[u16; NREGS as usize]) -> Option<u64> {
        let ftc = CHANNELS
            .iter()
            .filter_map(|c| self.until_ftc(regs, regs[usize::from(c.off >> 1)]));
        let fc = FC_CHANNELS
            .iter()
            .filter_map(|&(off, _)| self.until_fc(regs, regs[usize::from(off >> 1)]));
        ftc.chain(fc).min()
    }

    /// The machine tick of the next edge at which anything matches (`u64::MAX`: none; the engine not started). A device
    /// phase asks it several times, so it is kept from one match to the next.
    #[must_use]
    pub fn due(&self, regs: &[u16; NREGS as usize]) -> u64 {
        if !self.started() {
            return u64::MAX;
        }
        match self.next.0 {
            Some(t) => {
                debug_assert_eq!(t, self.find_due(regs), "the timing engine's due kept past a change");
                t
            }
            None => self.find_due(regs),
        }
    }

    /// [`Tdma::due`] of a started engine, from every compare.
    fn find_due(&self, regs: &[u16; NREGS as usize]) -> u64 {
        self.next_event(regs)
            .map_or(u64::MAX, |d| self.edge_at(self.edges.saturating_add(d)))
    }

    /// The due found is no longer known: something other than the engine's own operations may have moved a register or
    /// a counter (a load of the state).
    pub(super) const fn forget_due(&mut self) {
        self.next = Found(None);
    }

    /// The matches of the edge just taken.
    fn fire(&mut self, regs: &[u16; NREGS as usize], wrapped: bool, out: &mut Raised) {
        let f = self.ftc;
        for (i, c) in CHANNELS.iter().enumerate() {
            if regs[usize::from(c.off >> 1)] != f {
                continue;
            }
            if let Some(h) = self.hits.get_mut(i) {
                *h = h.wrapping_add(1);
            }
            match c.act {
                Act::Raise(s) => {
                    out.add(u32::from(s));
                    // the sleep's end: FTC reaching FTCITR in the frame FCITR names
                    if u32::from(s) == S_FTC && self.fc == regs[slot(FCITR)] {
                        out.add(S_SLEEP);
                        self.n_sleep = self.n_sleep.wrapping_add(1);
                    }
                }
                Act::On(l) => {
                    if self.lines & (1 << l) == 0
                        && let Some(r) = self.rises.get_mut(usize::from(l))
                    {
                        *r = r.wrapping_add(1);
                    }
                    self.lines |= 1 << l;
                }
                Act::Off(l) => self.lines &= !(1 << l),
                Act::Pulse(p) => {
                    if let Some(n) = self.pulses.get_mut(usize::from(p)) {
                        *n = n.wrapping_add(1);
                    }
                }
            }
        }
        if wrapped {
            for (j, &(off, s)) in FC_CHANNELS.iter().enumerate() {
                if regs[usize::from(off >> 1)] == self.fc {
                    out.add(u32::from(s));
                    if let Some(h) = self.fc_hits.get_mut(j) {
                        *h = h.wrapping_add(1);
                    }
                }
            }
        }
    }

    /// Brings the engine to machine tick `now`: every edge at or before it taken, each match applied at its own edge.
    pub fn sync(&mut self, regs: &[u16; NREGS as usize], now: u64, out: &mut Raised) {
        if !self.started() {
            return;
        }
        let target = self.edges_by(now);
        if self.next.0.is_some_and(|due| now < due) {
            // no match by `now`, and the next one stays at its tick
            if self.edges < target {
                self.advance(regs, target - self.edges);
                self.edges = target;
            }
            return;
        }
        while self.edges < target {
            let left = target - self.edges;
            match self.next_event(regs) {
                Some(d) if d <= left => {
                    self.advance(regs, d - 1);
                    self.edges += d - 1;
                    let wrapped = self.step(regs);
                    self.edges += 1;
                    self.fire(regs, wrapped, out);
                }
                _ => {
                    self.advance(regs, left);
                    self.edges = target;
                }
            }
        }
        self.next = Found(Some(self.find_due(regs)));
    }

    /// FTC and FC as they would read at `now`, changing nothing.
    #[must_use]
    pub fn project(&self, regs: &[u16; NREGS as usize], now: u64) -> (u16, u16) {
        let mut t = self.clone();
        let mut out = Raised::default();
        t.sync(regs, now, &mut out);
        (t.ftc, t.fc)
    }

    /// RET written, either half, from either side (after the block's sync to the write's time): a load armed and not
    /// yet triggered by an event is disarmed; one an event already scheduled stays \[D\].
    pub fn ret_written(&mut self) {
        self.load_armed = false;
    }

    /// A register write the engine takes (after [`Tdma::sync`] to the write's time, the value already stored in the
    /// latches): a counter loaded, the quarter bit changed, the load armed.
    pub fn wrote(&mut self, regs: &[u16; NREGS as usize], off: u32) {
        match off {
            FTC => self.ftc = regs[slot(FTC)],
            FC => self.fc = regs[slot(FC)],
            PSFTCWCR => {
                self.rebase();
                self.qb_sys = regs[slot(PSFTCWCR)].wrapping_add(1).max(1);
            }
            SFTCCR | FTCCR | FCCR => self.load_armed = true,
            _ => {}
        }
        if self.started() {
            self.next = Found(Some(self.find_due(regs)));
        }
    }

    // --- the sleep controller's timing -------------------------------------------------------------------------------

    /// A registered event at machine tick `t` (the engine synced to it): the timing captured, the load armed by the
    /// last write scheduled `CTSISETR + 1` sleep-clock edges on.
    pub fn event(&mut self, regs: &[u16; NREGS as usize], t: u64, out: &mut Raised) {
        let q = u64::from(self.qb_sys.max(1));
        let e = self.phase(t);
        self.cap = [((e + CAPTURE_LEAD) % q) as u16, self.ftc, self.fc];
        self.n_captures = self.n_captures.wrapping_add(1);
        out.add(S_LATCH);
        if self.load_armed {
            self.load_armed = false;
            self.load_in = u32::from(regs[slot(SETR)]) + 1;
        }
        self.scc_restart = true;
    }

    /// The armed load at machine tick `t` (the engine synced to it): FTC, FC and the prescaler take the written
    /// timing, and the skew from the running timing is recorded.
    pub fn load(&mut self, regs: &[u16; NREGS as usize], t: u64, out: &mut Raised) {
        let q = i64::from(self.qb_sys.max(1));
        let frame = (i64::from(regs[slot(FTCLR)]) + 1) * q;
        let fcs = i64::from(regs[slot(FCLR)]) + 1;
        let (s, f, c) = (
            i64::from(regs[slot(SFTCCR)]),
            i64::from(regs[slot(FTCCR)]),
            i64::from(regs[slot(FCCR)]),
        );
        let mut pos = (f - LOAD_FTC_AHEAD) * q + (s - LOAD_PHASE_AHEAD).rem_euclid(q) - LOAD_LEAD;
        let mut fc = c;
        if frame > 0 {
            fc += pos.div_euclid(frame);
            pos = pos.rem_euclid(frame);
        }
        let fc = fc.rem_euclid(fcs.max(1));
        // what the running timing was, for the skew
        let e_free = i64::try_from(self.phase(t)).unwrap_or(0);
        let free = (i64::from(self.fc) * frame) + i64::from(self.ftc) * q + e_free;
        let new = fc * frame + pos;
        let span = fcs * frame;
        let mut skew = (new - free).rem_euclid(span.max(1));
        if skew > span / 2 {
            skew -= span;
        }
        self.load_skew = i32::try_from(skew).unwrap_or(if skew < 0 { i32::MIN } else { i32::MAX });
        self.ftc = u16::try_from(pos / q).unwrap_or(u16::MAX);
        self.fc = u16::try_from(fc).unwrap_or(u16::MAX);
        let e = u64::try_from(pos % q).unwrap_or(0);
        // the last edge `e` system clocks before t
        let back = u128::from(e) * u128::from(self.clk_m) / u128::from(self.clk_s.max(1));
        self.t0 = t.saturating_sub(u64::try_from(back).unwrap_or(u64::MAX));
        self.edges = 0;
        self.forget_due();
        self.n_loads = self.n_loads.wrapping_add(1);
        out.add(S_LOAD);
    }

    // --- the report --------------------------------------------------------------------------------------------------

    /// The engine's line of the SoC's report.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, regs: &[u16; NREGS as usize], f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        write!(
            f,
            "ctsi.tdma: ftc={} fc={} ftclr={} fclr={} qb={} frames={} captures={} loads={} (skew {}) sleep-ints={} \
             hits",
            self.ftc,
            self.fc,
            regs[slot(FTCLR)],
            regs[slot(FCLR)],
            self.qb_sys,
            self.n_frames,
            self.n_captures,
            self.n_loads,
            self.load_skew,
            self.n_sleep
        )?;
        for h in &self.hits {
            write!(f, " {h}")?;
        }
        write!(
            f,
            " fc-hits {} {}  lines {:02X}",
            self.fc_hits[0], self.fc_hits[1], self.lines
        )?;
        write!(f, " rx {} tas {}", self.pulses[0], self.pulses[1])?;
        f.write_str("\n")
    }
}

// --- the registers through the bus -----------------------------------------------------------------------------------

impl Ctsi {
    /// A read of a timing-engine register (LLE mode's table): the block synced to the access (the sleep clock's events
    /// and the engine's edges before it taken), then the counter, the capture or the stored value.
    pub(super) fn tdma_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.sync(clock::ticks(a.time), fx);
        let Some(h) = self.lle.as_deref() else { return 0 };
        let v = match a.off {
            FTC => h.tdma.ftc,
            FC => h.tdma.fc,
            SFTCCR => h.tdma.cap[0],
            FTCCR => h.tdma.cap[1],
            FCCR => h.tdma.cap[2],
            o => h.latch.get(slot(o)).copied().unwrap_or(0),
        };
        u32::from(v)
    }

    /// A write of a timing-engine register: the block synced to the access (the old value governs the time before
    /// it), then the value stored and taken by the engine (a counter loaded, the quarter bit changed, the load armed).
    pub(super) fn tdma_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.sync(clock::ticks(a.time), fx);
        if let Some(h) = self.lle.as_deref_mut() {
            if let Some(s) = h.latch.get_mut(slot(a.off)) {
                *s = v as u16;
            }
            h.tdma.wrote(&h.latch, a.off);
        }
    }

    /// The CLOCK_CONTROL gate's input for the Lead3: whether the CTSI stops the DSP's clock. Never \[D\]: the DSP stops
    /// its own clock through the megacell's idle configuration at `IDLE` ([`super::dsp`]), so the core's `IDLE` gate
    /// holds it.
    #[must_use]
    pub const fn dsp_clock_stopped(&self) -> bool {
        false
    }

    /// The timing engine's outputs, LLE mode's (`None` in HLE mode): the strobe lines ([`LINE_TX`] … [`LINE_MFI_RX`])
    /// and the pulse counts ([`PULSE_RX`], [`PULSE_TAS`]), for the MFI and RF models to read.
    #[must_use]
    pub fn tdma_outputs(&self) -> Option<(u8, [u32; 2])> {
        self.lle.as_deref().map(|h| (h.tdma.lines, h.tdma.pulses))
    }

    /// Number of serial compare matches, independent of the DSP's interrupt acknowledgement.
    #[must_use]
    pub fn serial_compares(&self) -> u32 {
        self.lle.as_deref().map_or(0, |h| h.tdma.hits[SCSB_COMPARE])
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    /// [`owns`] is the engine's counters and registers, the frame compares and every compare of [`CHANNELS`], at every
    /// offset of the block and past it (an odd one never: the registers are halfwords).
    #[test]
    fn the_engine_owns_its_counters_and_its_compares() {
        let listed = |off: u32| {
            matches!(
                off,
                FTC | FC | FTCLR | FCLR | PSFTCWCR | SFTCCR | FTCCR | FCCR | SETR | FCITR | FC2ITR
            ) || CHANNELS.iter().any(|c| u32::from(c.off) == off)
        };
        for off in 0..2 * NREGS + 0x100 {
            assert_eq!(owns(off), listed(off), "+0x{off:03X}");
        }
    }

    /// The schedule's 128-bit forms, the reference for its 64-bit paths.
    fn edge_at_wide(t: &Tdma, k: u64) -> u64 {
        let s = u128::from(t.clk_s.max(1));
        let n = (u128::from(k) * t.per_edge()).div_ceil(s);
        t.t0.saturating_add(u64::try_from(n).unwrap_or(u64::MAX))
    }

    fn edges_by_wide(t: &Tdma, now: u64) -> u64 {
        if now <= t.t0 || t.per_edge() == 0 {
            return 0;
        }
        let n = u128::from(now - t.t0) * u128::from(t.clk_s) / t.per_edge();
        u64::try_from(n).unwrap_or(u64::MAX)
    }

    #[test]
    fn the_schedules_64_bit_paths_give_the_128_bit_numbers() {
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for (clk_m, clk_s) in [
            (26_000_000u64, 13_000_000u64),
            (13_000_000, 13_000_000),
            (1, 1),
            (1 << 40, 7),
        ] {
            for qb in [1u16, 12, 48, u16::MAX] {
                let t = Tdma {
                    clk_m,
                    clk_s,
                    qb_sys: qb,
                    t0: 1_000,
                    ..Tdma::ZEROED
                };
                for k in [0u64, 1, 2, 1 << 20, 1 << 40, u64::MAX / 2, u64::MAX] {
                    assert_eq!(t.edge_at(k), edge_at_wide(&t, k), "edge_at({k}) {clk_m} {clk_s} {qb}");
                }
                for _ in 0..2_000 {
                    let k = next() >> (next() % 64);
                    assert_eq!(t.edge_at(k), edge_at_wide(&t, k));
                    let now = next() >> (next() % 64);
                    assert_eq!(t.edges_by(now), edges_by_wide(&t, now), "edges_by({now})");
                }
            }
        }
    }

    /// The due kept from one match to the next is the one every compare gives, and an engine that keeps it does what one
    /// that looks for it each time does: through syncs of every length, writes of every register and loads, with the
    /// counters inside and above their limits. Before its due a sync matches nothing and leaves it where it is.
    #[test]
    fn the_kept_due_is_the_one_every_compare_gives() {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 8) % n
        };
        let owned: Vec<u32> = (0..NREGS * 2).filter(|&off| owns(off)).collect();
        let (mut matches, mut quiet) = (0, 0);
        for round in 0..200 {
            // short frames, so that everything matches and wraps often
            let limit = [7, 40, 4_999, 0xFFFF][round % 4];
            let mut regs = [0u16; NREGS as usize];
            for &off in &owned {
                regs[slot(off)] = next(limit + limit / 4 + 2) as u16;
            }
            regs[slot(PSFTCWCR)] = next(13) as u16;
            let mut kept = Tdma::ZEROED;
            let mut now = next(1_000);
            kept.start(&regs, now, [0, 26_000_000][round % 2], 13_000_000);
            for step in 0..400 {
                let mut plain = kept.clone();
                plain.forget_due();
                let (mut a, mut b) = (Raised::default(), Raised::default());
                match next(8) {
                    0 => {
                        let off = owned[next(owned.len() as u64) as usize];
                        regs[slot(off)] = if next(4) == 0 { next(0x1_0000) } else { next(limit + 2) } as u16;
                        kept.wrote(&regs, off);
                        plain.wrote(&regs, off);
                    }
                    1 if step % 5 == 0 => {
                        kept.load(&regs, now, &mut a);
                        plain.load(&regs, now, &mut b);
                    }
                    _ => {
                        let due = kept.due(&regs);
                        now += match next(3) {
                            0 => next(60),
                            1 => next(3 * 24 * (limit + 1)),
                            // to the due, or the tick before it
                            _ => due.saturating_sub(now).min(1 << 40).saturating_sub(next(2)),
                        };
                        let (lines, pulses, hits) = (kept.lines, kept.pulses, kept.hits);
                        kept.sync(&regs, now, &mut a);
                        plain.sync(&regs, now, &mut b);
                        if now < due {
                            assert!(a.is_empty() && (lines, pulses, hits) == (kept.lines, kept.pulses, kept.hits));
                            assert_eq!(kept.find_due(&regs), due, "an edge without a match moved the next one");
                            quiet += 1;
                        } else {
                            matches += 1;
                        }
                    }
                }
                assert_eq!(kept, plain, "round {round} step {step}");
                assert_eq!(a, b, "round {round} step {step}: the raises");
                assert_eq!(kept.due(&regs), kept.find_due(&regs), "round {round} step {step}");
            }
        }
        assert!(matches > 5_000 && quiet > 5_000, "{matches} {quiet}");
    }
}
