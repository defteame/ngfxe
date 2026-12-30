// SPDX-License-Identifier: MPL-2.0

//! CTSI, the UPP8M interrupt controller and MCU system timer at `0x06010000` (window `0x12E`, halfword registers).
//!
//! The block holds:
//! - seven 16-bit interrupt groups, each with a write-1-to-set / write-1-to-clear mask pair and a write-1-to-clear
//!   pending latch (groups 0–1 carry the FIQ sources `0x000`–`0x017`, groups 2–6 the IRQ sources `0x400`–`0x443`);
//! - two one-hot master command ports driving interrupt-disable nesting depths;
//! - the MCU timer (`MTPCR`/`MTPLR`/`MTCR`/`MTITR`): a /160 prescaler and a 16-bit counter compared with a match
//!   register, raising the OS tick `0x408`;
//! - the 20-bit sleep clock counter `SCC` and the Registered Event Time `RET` (an arrival raises `0x407`);
//! - the 1 ms call timer (`0x40F`);
//! - the clock controls, among them the MCU clock gate (CC1 bits 4 and 5);
//! - CTSIARR, whose write is the software reset.
//!
//! What it simplifies is its known-limitations row (`ngfxe-ip-upp::ctsi`).
//!
//! Time is machine ticks (26 MHz on every registered UPP board). The native methods take a tick; [`Device`] and
//! [`Timed`] convert from master [`Time`] ([`crate::clock`]). Input edge `e` falls at `t0 + ceil(e·clk_m/clk_in)`, in
//! wrapping 64-bit arithmetic ([`CeilEdgeSchedule`]).
//!
//! The controller is the machine's IRQ fabric: every raise ends in [`Ctsi::raise_source`] and every lower in
//! [`Ctsi::lower_source`] (`docs/architecture/machine.md#effects`). Its own raises (`0x408`, `0x407`, `0x40F`) go
//! through [`Effects`] like any device's: deferred and counted inside an access bracket, applied at once by the holder
//! from a tick. In the assembled machine the CTSI never raises inside an access, because its due is its next input edge
//! and the device phase syncs every edge first; the deferred path stays, and the device tests reach it.
//!
//! Calls into other models go through ports, one per peer (`docs/architecture/machine.md#ports`): [`AckPort`] (the
//! UIF's keypad latches), [`SimClockPort`] (the SIM UART's clock), [`RegEventPort`] (the DSP's registered event at
//! each `SCC == RET` arrival) and [`ResetPathPort`] (the reset path's CTSIARR decode). The operations take all four as
//! a single generic, [`CtsiPorts`]; [`Ports`] builds it from four adapters the node supplies, and `()` is the block
//! alone ([`Device`] and [`Timed`] use it). The DSP's own calls ([`Ctsi::dsp_read_scc`], [`Ctsi::dsp_write_ret`])
//! return the arrivals their sync found instead ([`RegEvents`]), since the DSP is mid-call there.
//!
//! In LLE mode the DSP half is attached ([`Ctsi::attach_dsp_half`], [`dsp`]). The block then dispatches both masters
//! through [`dsp::REGS_LLE`] and keeps the DSP's masks, the two-sided clock control and the TDMA timing engine
//! ([`tdma`]) in the half's section. HLE mode never attaches it, so LLE mode changes nothing of HLE mode's: [`REGS`],
//! the `upp.ctsi` section, the timer, the fabric and the due.
//!
//! TIKU's revision ([`tiku::TikuCtsi`]) is the same block in TI's TIKU die (the Nokia 6230), with two more MCU banks, a
//! second DSP's masks and the registers past this window. It wraps this block with its own part, register table and
//! section; nothing here knows it.

use core::fmt;
use core::num::NonZeroU64;

use ngfxe_emu_bus::{Device, Fidelity, RegTable, Rung, regs};
use ngfxe_emu_core::lle::LlePart;
use ngfxe_emu_core::{Access, CeilEdgeSchedule, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};
use ngfxe_emu_state::Visit;

use crate::clock;

mod clocks;
pub mod dsp;
mod dsp_side;
mod irq;
pub mod meter;
mod ports;
mod regs;
mod report;
pub mod tdma;
pub mod tiku;
mod time;

pub use ports::{AckPort, CtsiPorts, Ports, RegEventPort, RegEvents, ResetPathPort, SimClockPort};

// --- geometry --------------------------------------------------------------------------------------------------------

/// The block's base \[C\] (the firmware's access-control table). The node's region table decodes it.
pub const BASE: u32 = 0x0601_0000;
/// The window \[C\].
pub const SIZE: u32 = 0x12E;
/// Halfword slots in the window.
pub const NREGS: u32 = SIZE / 2;
/// Interrupt groups \[C\].
pub const GROUPS: usize = 7;
/// The groups that carry the FIQ sources, 0 and 1 \[C\].
pub const FIQ_GROUPS: usize = 2;

// --- the source-id space ---------------------------------------------------------------------

/// `HW_IRQ_ID_OFFSET` \[C\]: ids at and above it are IRQ sources.
pub const IRQ_ID_OFFSET: u32 = 0x400;
/// One past the last valid id (`0x400 + 0x44`) \[C\].
pub const IRQ_AMOUNT: u32 = 0x444;
/// IRQ sources, `0x400..0x443`.
pub const SOURCES_HI: u32 = 68;
/// FIQ sources, `0x000..0x017`.
pub const SOURCES_LO: u32 = 24;
/// No source.
pub const IRQ_NONE: u32 = 0xFFFF_FFFF;
/// The four level-high MCU software interrupts `0x401..0x404`, group 2 bits 14..11: pending whenever read \[C\].
pub const SWINT_MASK: u16 = 0x7800;
// The sources other blocks drive are the node's wiring (`ngfxe_node_upp::wiring`): `HW_UEMInt` (`0x400`, group 2
// bit 15), the MDI's `HW_D2MInt` and `HW_M2DInt` (`0x405`, `0x406`, group 2 bits 10 and 9), its state machines'
// `HW_D2MSMInt` and `HW_M2DSMInt` (`0x427`, `0x428`, IIDR5 bits 1 and 0), and others. The ids below are the
// controller's own units' (the MCU timer, the call timer and the registered event).

/// `HW_MCURegTimeEventInt`, group 2 bit 8: SCC arrived at RET.
pub const IRQ_REG_TIME_EVENT: u32 = 0x407;
/// The OS tick, group 2 bit 7: MTCR reached MTITR.
pub const IRQ_MCU_TIMER: u32 = 0x408;
/// `HW_CallTimerInt`, group 2 bit 0: the call timer's 1 ms tick.
pub const IRQ_CALL_TIMER: u32 = 0x40F;

// --- register offsets (Nokia's names) -----------------------------------------------------------

/// `CTSIARR`: bit 9 the busy bit (never reads set); a write of 4 or 8 is the software reset.
pub const ARR: u32 = 0x0000;
/// `CTSIMCUIMSR<g+1>`: group `g`'s mask-SET.
#[must_use]
pub const fn imsr(g: u32) -> u32 {
    0x0008 + 4 * g
}
/// `CTSIMCUIMCR<g+1>`: group `g`'s mask-CLEAR (reads back the enable mask).
#[must_use]
pub const fn imcr(g: u32) -> u32 {
    0x000A + 4 * g
}
/// `CTSIMCUIMMR`: the IRQ master command port.
pub const IMMR: u32 = 0x0024;
/// `CTSIMCUIMMCVR`: the IRQ-disable nesting depth.
pub const IMMCVR: u32 = 0x0026;
/// `CTSIMCUFMMR`: the FIQ master command port.
pub const FMMR: u32 = 0x0028;
/// `CTSIMCUFMMCVR`: the FIQ-disable nesting depth.
pub const FMMCVR: u32 = 0x002A;
/// `CTSISCCHR`: SCC\[19:4\].
pub const SCCHR: u32 = 0x0038;
/// `CTSISCCLR`: SCC\[3:0\].
pub const SCCLR: u32 = 0x003A;
/// `CTSIRETHR`: RET\[19:4\].
pub const RETHR: u32 = 0x0040;
/// `CTSIRETLR`: RET\[3:0\].
pub const RETLR: u32 = 0x0042;
/// `CTSIDSPGPTR`: DSP-written storage the `0x407` ISR reads.
pub const DSPGPTR: u32 = 0x00FE;
/// `CTSICTCWCR`: the call timer's word.
pub const CTCWCR: u32 = 0x010E;
/// `CTSIMTPCR`: the prescale counter (counts down).
pub const MTPCR: u32 = 0x0112;
/// `CTSIMTPLR`: the prescaler load.
pub const MTPLR: u32 = 0x0114;
/// `CTSIMTCR`: the free-running 16-bit counter.
pub const MTCR: u32 = 0x0116;
/// `CTSIMTITR`: the match.
pub const MTITR: u32 = 0x0118;

/// Group `g`'s pending/ack register `CTSIIIDR<g+1>`: groups 0/1 at `+0xB8`/`+0xBA`, 2..6 at `+0x100..+0x108` \[C\];
/// `0xFFFF_FFFF` past the last group.
#[must_use]
pub const fn iidr_off(group: u32) -> u32 {
    match group {
        0 => 0x00B8,
        1 => 0x00BA,
        g if g < GROUPS as u32 => 0x0100 + 2 * (g - 2),
        _ => 0xFFFF_FFFF,
    }
}

// --- constants of the behaviour --------------------------------------------------------------------------------------

/// MTPLR's reset value by default: 0x9F divides by 160 \[D\].
pub const MTPLR_RESET_DEFAULT: u16 = 0x9F;
/// The value the firmware's `wos_upp.c` writes to MTPLR \[C\].
pub const PRESCALER_9F: u16 = 0x009F;
/// The divide that value makes: 160.
pub const DIVIDE_9F: u32 = PRESCALER_9F as u32 + 1;
/// The timer input clock, a board fact passed to [`Ctsi::set_clock`]: 32,768 Hz \[D\]. The model reads it nowhere.
pub const TIMER_INPUT_HZ_DEFAULT: u32 = 32_768;
/// SCC and RET are 20 bits \[D\].
pub const SCC_BITS: u32 = 20;
/// `2^20`: one SCC lap.
pub const SCC_MOD: u32 = 1 << SCC_BITS;
/// The 20-bit mask.
pub const SCC_MASK: u32 = SCC_MOD - 1;
/// RET's reset value, all ones \[S\] (Nokia's model).
pub const RET_RESET: u32 = 0xF_FFFF;
/// DSPGPTR's reset value \[S\].
pub const DSPGPTR_RESET: u16 = 0xFFFF;
/// CC1 bit 11: the call timer runs \[C\].
pub const CC1_CALL_TIMER: u16 = 0x0800;
/// The call timer's system clock by default: 13 MHz \[C\].
pub const SYS_HZ_DEFAULT: u32 = 13_000_000;
/// CTCWCR's reset value \[S\].
pub const CTCWCR_RESET: u16 = 0x2A51;
/// CC1 bit 4: the MCU clock runs \[D\].
pub const CC1_MCU_CLOCK: u16 = 0x0010;
/// CC1 bit 5: the sleep is deep \[D\].
pub const CC1_DEEP_SLEEP: u16 = 0x0020;
/// CC1 bit 9: the SIM clock runs \[D, validated: the SIM UART's timing, `crate::simif`\]. The node hands it to the SIM
/// UART with SFS ([`SimClockPort`]).
pub const CC1_SIM_CLOCK: u16 = 0x0200;
/// CC1's reset value: bit 4 \[D\], bit 3 \[S\].
pub const CC1_RESET: u16 = 0x0018;
/// CTSIARR's busy bit: it always reads 0 \[C\].
pub const ARR_BUSY: u16 = 0x0200;
/// What a CTSIARR read may return: everything but the busy bit.
pub const ARR_READ_MASK: u16 = 0xFFFF ^ ARR_BUSY;
/// CTSIARR bits 3:2: the software reset's command, read back as the cause \[C\].
pub const ARR_RESET_CMDS: u16 = 0x000C;

// --- the source tables, as runs --------------------------------------------------------------

/// One run of the firmware's source tables: ids `first_id..first_id+count` on `group`, bits descending from
/// `first_bit` \[C\].
#[derive(Copy, Clone, Debug)]
struct SrcRun {
    first_id: u16,
    group: u8,
    first_bit: u8,
    count: u8,
}

const SRC_RUNS: [SrcRun; 8] = [
    SrcRun {
        first_id: 0x000,
        group: 0,
        first_bit: 11,
        count: 12,
    },
    SrcRun {
        first_id: 0x00C,
        group: 1,
        first_bit: 11,
        count: 12,
    },
    SrcRun {
        first_id: 0x400,
        group: 2,
        first_bit: 15,
        count: 16,
    },
    SrcRun {
        first_id: 0x410,
        group: 3,
        first_bit: 8,
        count: 9,
    },
    SrcRun {
        first_id: 0x419,
        group: 4,
        first_bit: 15,
        count: 16,
    },
    SrcRun {
        first_id: 0x429,
        group: 5,
        first_bit: 13,
        count: 12,
    },
    // group 5 bit 1 is skipped [C]
    SrcRun {
        first_id: 0x435,
        group: 5,
        first_bit: 0,
        count: 1,
    },
    SrcRun {
        first_id: 0x436,
        group: 6,
        first_bit: 13,
        count: 14,
    },
];

/// The bits of each group that carry an IRQ source: the runs flattened.
const IRQ_BITS: [u16; GROUPS] = [0x0000, 0x0000, 0xFFFF, 0x01FF, 0xFFFF, 0x3FFD, 0x3FFF];

/// `(group, bit)` of a source id, or `None` when the id is in neither table.
#[must_use]
pub fn src_lookup(id: u32) -> Option<(u32, u32)> {
    SRC_RUNS.iter().find_map(|r| {
        let first = u32::from(r.first_id);
        if id >= first && id < first + u32::from(r.count) {
            Some((u32::from(r.group), u32::from(r.first_bit) - (id - first)))
        } else {
            None
        }
    })
}

/// A raise of an id in neither descriptor table, which is dropped. The fabric's holder prints this line to stderr
/// inside the drain that applied the raise.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct UnknownSource(pub u32);

impl fmt::Display for UnknownSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[ctsi] raise of int_id 0x{:X}, which is in neither descriptor table (valid: 0x000-0x017, 0x400-0x443)",
            self.0
        )
    }
}

impl core::error::Error for UnknownSource {}

/// [`Ctsi::set_clock`] refused a ratio: a zero, or a divider outside `1..=u32::MAX`. A zero divider would freeze the
/// timer silently, which the firmware's delay-loop calibration cannot detect.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct InvalidClock;

impl fmt::Display for InvalidClock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the CTSI timer's clock ratio is refused (a zero or out-of-range divider)")
    }
}

impl core::error::Error for InvalidClock {}

/// A call a register handler makes out of the block as its last act. The table's handlers cannot take the ports, so
/// [`Ctsi::write_with`] makes it right after the handler returns, inside the same bracket.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
enum Call {
    Ack { group: u32, bits: u16 },
    Clock { now: u64, sfs: u16, cc1: u16 },
    Arr { pc: u32, value: u32 },
}

/// What a tick of the block may move that another model or a processor reads ([`Ctsi::outputs`]). The node compares
/// two snapshots across a tick or an access (its quiet device phases and quiet ports).
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub struct Outputs {
    /// Each group's pending word ([`Ctsi::pending_of`]).
    pub pending: [u16; GROUPS],
    /// The DSP's requests ([`Ctsi::dsp_requests`]; none in HLE mode).
    pub requests: [u16; GROUPS],
    /// The MCU's IRQ and FIQ lines and its clock.
    pub mcu: (bool, bool, bool),
    /// The system select ([`Ctsi::system_select`]).
    pub sssr: u16,
    /// The DSP half's `CTSIRTC` (0 in HLE mode).
    pub rtc: u16,
    /// The timing engine's strobe lines and pulses ([`Ctsi::tdma_outputs`]; none in HLE mode).
    pub engine: (u8, [u32; 2]),
}

/// What a sync of the block can move of its outputs ([`Ctsi::ticked`]): the pending words, and the timing engine's lines
/// and pulses.
pub type Ticked = ([u16; GROUPS], Option<(u8, [u32; 2])>);

/// How the machine configures the block.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct CtsiConfig {
    /// The machine clock; 0 leaves the timer at one input edge per tick.
    pub machine_hz: u64,
    /// The timer's input clock (32,768 Hz).
    pub timer_hz: u32,
    /// MTPLR's reset value; 0 keeps the model's default (0x9F).
    pub mtplr_reset: u16,
    /// Hold the MCU timer counter at zero until the guest loads its prescaler.
    pub timer_start_on_reload: bool,
    /// The call timer's system clock; 0 keeps the model's default (13 MHz).
    pub sys_hz: u32,
}

impl CtsiConfig {
    /// The machine's configuration at `machine_hz`: the 32,768 Hz timer input and the model's defaults.
    #[must_use]
    pub const fn machine(machine_hz: u64) -> CtsiConfig {
        CtsiConfig {
            machine_hz,
            timer_hz: TIMER_INPUT_HZ_DEFAULT,
            mtplr_reset: 0,
            timer_start_on_reload: false,
            sys_hz: 0,
        }
    }
}

/// The timer start latch is present only on revisions that start on a reload write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct TimerStart(Option<bool>);

impl Visit for TimerStart {
    fn visit(&mut self, v: &mut dyn ngfxe_emu_state::Visitor) {
        if let Some(started) = &mut self.0 {
            ngfxe_emu_core::visit::visit_wire::<bool, _>(v, started, "d->mt_started");
        }
    }
}

/// The timer projected to a time, changing nothing.
#[derive(Copy, Clone, Debug, Default)]
struct Proj {
    mtpcr: u16,
    mtcr: u16,
    edges: u64,
    incs: u64,
    matches: u64,
}

/// One CTSI (its peers are [`CtsiPorts`], not fields). The fields are in the order of the saved section (`upp.ctsi`),
/// which `#[derive(Visit)]` follows.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
#[schema(prefix = "d->")]
pub struct Ctsi {
    // --- the interrupt controller ------------------------------------------------------------------------------------
    /// The CTSIARR latch (bit 9 never reads set; bits 3:2 the reset cause).
    #[state]
    pub arr: u16,
    /// CTSIARR writes.
    #[state]
    pub n_arr_writes: u32,
    /// 1 = masked. Write-1-to-set at IMSR, write-1-to-clear at IMCR.
    #[state]
    pub mask: [u16; GROUPS],
    /// 1 = pending. Write-1-to-clear.
    #[state]
    pub pending: [u16; GROUPS],
    /// The pc of the last IMMR push (0x10).
    #[state]
    pub immr_off_pc: u32,
    /// The pc of the last IMMR pop or reset (0x08, 0x04).
    #[state]
    pub immr_on_pc: u32,
    /// The tick of the last push.
    #[state]
    pub immr_off_at: u64,
    /// The tick of the last pop or reset.
    #[state]
    pub immr_on_at: u64,
    /// IMMR pushes.
    #[state]
    pub n_immr_off: u32,
    /// IMMR pops and resets.
    #[state]
    pub n_immr_on: u32,
    /// IMMR commands by value `v & 0xF`.
    #[state]
    pub n_immr_cmd: [u32; 16],
    /// FMMR commands by value `v & 0xF`.
    #[state]
    pub n_fmmr_cmd: [u32; 16],
    /// Derived: IRQ depth == 0 (report only, saved).
    #[state]
    pub irq_enabled: bool,
    /// Derived: FIQ depth == 0 (report only, saved).
    #[state]
    pub fiq_enabled: bool,
    /// CTSIMCUIMMCVR: the IRQ-disable nesting depth (0x10 push, 0x08 pop, 0x04 := 0).
    #[state]
    pub immcvr: u16,
    /// CTSIMCUFMMCVR: the FIQ-disable nesting depth.
    #[state]
    pub fmmcvr: u16,
    /// The deepest IRQ nesting seen.
    #[state]
    pub immcvr_max: u16,
    /// IMMR pops at depth 0 (held at 0 \[S\], counted).
    #[state]
    pub n_immr_stray_pop: u32,
    /// FMMR pops at depth 0.
    #[state]
    pub n_fmmr_stray_pop: u32,
    /// IMMR resets (0x04) issued at depth > 1.
    #[state]
    pub n_immr_reset_absorbed: u32,
    /// The last IMMR command.
    #[state]
    pub last_immr_cmd: u16,
    /// The last FMMR command.
    #[state]
    pub last_fmmr_cmd: u16,

    // --- the MCU timer -----------------------------------------------------------------------------------------------
    /// `+0x112` the prescale counter (counts down).
    #[mark(0x4354_0001)]
    #[state]
    pub mtpcr: u16,
    /// `+0x114` the prescaler load.
    #[state]
    pub mtplr: u16,
    /// `+0x116` the free-running 16-bit counter.
    #[state]
    pub mtcr: u16,
    /// `+0x118` the match.
    #[state]
    pub mtitr: u16,
    /// Whole machine ticks per input edge: a report (the edges run on the exact ratio).
    #[fact("the timer's input period")]
    pub input_period: u32,
    /// The machine side of the edge ratio (1 = unset).
    #[fact("the timer clock ratio (machine side)")]
    pub clk_m: u64,
    /// The input side of the edge ratio (1 = unset).
    #[fact("the timer clock ratio (input side)")]
    pub clk_in: u32,
    /// Input edges consumed since `t0`.
    #[state]
    pub edges_done: u64,
    /// The tick of edge `edges_done + 1`.
    #[state]
    pub next_edge: u64,
    /// MTPLR's value after a reset: a board fact \[D\].
    #[fact("MTPLR's reset value")]
    pub mtplr_reset: u16,
    /// The epoch the edges count from: the reset, or the last [`Ctsi::set_clock`].
    #[state]
    pub t0: u64,
    /// Input edges consumed since reset.
    #[state]
    pub n_input_edges: u64,
    /// MTCR increments.
    #[state]
    pub n_mtcr_incs: u64,
    /// MTCR == MTITR crossings.
    #[state]
    pub n_match: u64,
    /// Raises that reached this controller.
    #[state]
    pub n_raise: u64,
    /// Lowers that reached this controller.
    #[state]
    pub n_lower: u64,

    // --- the sleep clock counter and the Registered Event Time -------------------------------------------------------
    /// The 20-bit sleep clock counter.
    #[mark(0x4354_0002)]
    #[state]
    pub scc: u32,
    /// The 20-bit Registered Event Time.
    #[state]
    pub ret: u32,
    /// `+0xFE` DSP-written storage.
    #[state]
    pub dspgptr: u16,
    /// SCC == RET arrivals (0x407 raises).
    #[state]
    pub n_regev: u64,
    /// RET written through the DSP port.
    #[state]
    pub n_ret_dsp_writes: u64,
    /// MCU-side RET writes (measured 0 on the two RH-20 builds).
    #[state]
    pub n_ret_mcu_writes: u32,
    /// MCU-side DSPGPTR writes.
    #[state]
    pub n_gptr_mcu_writes: u32,

    // --- the call timer ----------------------------------------------------------------------------------------------
    /// `+0x10E` the call timer's word.
    #[state]
    pub ctcwcr: u16,
    /// Derived: CC1 bit 11 (saved).
    #[state]
    pub ct_running: bool,
    /// The tick of the next 0x40F.
    #[state]
    pub ct_next: u64,
    /// 0x40F raises.
    #[state]
    pub n_ct_ticks: u64,
    /// The machine rate (a board fact; 0 = the tick is a system clock).
    #[fact("the machine clock")]
    pub machine_hz: u64,
    /// The call timer's system clock (a board fact).
    #[fact("the system clock")]
    pub sys_hz: u32,
    /// Every bit a mask-CLEAR write has named (the source audit, report only).
    #[state]
    pub ever_unmasked: [u16; GROUPS],
    /// Every bit the fabric has raised (the source audit, report only).
    #[state]
    pub ever_raised: [u16; GROUPS],
    /// CTSISSSR/SSCR's shared word (the system select, a set/clear pair).
    #[state]
    pub sssr: u16,
    /// Never written: a dead field, kept in the saved layout.
    #[state]
    pub sscr: u16,
    /// CTSISWDCR storage.
    #[state]
    pub swdcr: u16,

    // --- clock control and the MCU clock gate ------------------------------------------------------------------------
    /// CTSISFSSR/SFSCR's word (the SIM clock divider).
    #[mark(0x4354_0003)]
    #[state]
    pub sfs: u16,
    /// CTSIMCUCCSR1/CCCR1's word (bit 4 the MCU clock, 5 deep, 9 the SIM clock, 11 the call timer).
    #[state]
    pub cc1: u16,
    /// Stops of the MCU clock.
    #[state]
    pub n_mcu_stops: u64,
    /// ...the deep ones.
    #[state]
    pub n_mcu_deep_stops: u64,
    /// Wake-ups.
    #[state]
    pub n_mcu_wakes: u64,
    /// Ticks spent stopped.
    #[state]
    pub mcu_stopped_ticks: u64,
    /// The tick the current stop began.
    #[state]
    pub mcu_stopped_at: u64,
    /// CTSIMCUCCSR2/CCCR2's word (storage).
    #[state]
    pub cc2: u16,
    #[state]
    mt_start: TimerStart,

    // --- not state ---------------------------------------------------------------------------------------------------
    /// The call the running register handler made, for [`Ctsi::write_with`] to make (always `None` at a boundary).
    #[skip(transient)]
    call: Option<Call>,
    /// Arrivals the running register handler's sync found, for the access to deliver (always empty at a boundary).
    #[skip(transient)]
    regev: RegEvents,
    /// `SCSBFTCR`'s matches the node has not taken yet ([`Ctsi::take_scsb_matches`]): the UPP node sends the SCU's
    /// scheduled frame for each in the step of the match, so at its boundaries it is 0; a node that sends none (TIKU's)
    /// leaves it counting, read by nothing.
    #[skip(transient)]
    scsb_owed: u32,
    /// The DSP half, in LLE mode only ([`Ctsi::attach_dsp_half`]). Whether it is there is wiring; what it holds is
    /// saved in its own section, [`dsp::SECTION`], never in this one.
    #[skip(wiring)]
    lle: Option<LlePart<dsp::DspHalf>>,
}

/// The `upp.ctsi` section's version.
pub const STATE_VERSION: u32 = 1;
/// The section leaf (`upp.ctsi` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("ctsi", STATE_VERSION);

impl Default for Ctsi {
    fn default() -> Self {
        Ctsi::new()
    }
}

/// One master command on a nesting counter.
fn mm_cmd(cvr: &mut u16, stray: &mut u32, v: u32) {
    match v as u16 {
        // one deeper, held at 0xFFFF
        0x0010 => *cvr = cvr.saturating_add(1),
        0x0008 => {
            if *cvr != 0 {
                *cvr -= 1;
            } else {
                *stray = stray.wrapping_add(1);
            }
        }
        0x0004 => *cvr = 0,
        _ => {}
    }
}

/// LLE mode's SCC after `n` input edges from `scc`, restarting after each arrival at `ret` (`restart`: an arrival just
/// happened, so the next edge restarts it). [`Ctsi::scc_advance_lle`]'s count in closed form.
const fn scc_after(scc: u32, ret: u32, restart: bool, mut n: u64) -> u32 {
    let mut s = scc as u64;
    let r = (ret & SCC_MASK) as u64;
    if restart {
        if n == 0 {
            return scc;
        }
        n -= 1;
        s = 0;
        if r == 0 {
            // every edge is an arrival
            return 0;
        }
    }
    let d = match (r.wrapping_sub(s)) & SCC_MASK as u64 {
        0 => SCC_MOD as u64,
        d => d,
    };
    if n < d {
        return ((s + n) & SCC_MASK as u64) as u32;
    }
    n -= d;
    if n == 0 {
        return r as u32;
    }
    // the restart edge, then laps of RET + 1 edges from 0
    ((n - 1) % (r + 1)) as u32
}

const fn nz(v: u64) -> NonZeroU64 {
    match NonZeroU64::new(v) {
        Some(n) => n,
        // unreachable: the ratio is 1:1 until set and set_clock refuses a zero
        None => NonZeroU64::MIN,
    }
}

impl Ctsi {
    fn zeroed() -> Ctsi {
        Ctsi {
            arr: 0,
            n_arr_writes: 0,
            mask: [0; GROUPS],
            pending: [0; GROUPS],
            immr_off_pc: 0,
            immr_on_pc: 0,
            immr_off_at: 0,
            immr_on_at: 0,
            n_immr_off: 0,
            n_immr_on: 0,
            n_immr_cmd: [0; 16],
            n_fmmr_cmd: [0; 16],
            irq_enabled: false,
            fiq_enabled: false,
            immcvr: 0,
            fmmcvr: 0,
            immcvr_max: 0,
            n_immr_stray_pop: 0,
            n_fmmr_stray_pop: 0,
            n_immr_reset_absorbed: 0,
            last_immr_cmd: 0,
            last_fmmr_cmd: 0,
            mtpcr: 0,
            mtplr: 0,
            mtcr: 0,
            mtitr: 0,
            input_period: 0,
            clk_m: 0,
            clk_in: 0,
            edges_done: 0,
            next_edge: 0,
            mtplr_reset: 0,
            t0: 0,
            n_input_edges: 0,
            n_mtcr_incs: 0,
            n_match: 0,
            n_raise: 0,
            n_lower: 0,
            scc: 0,
            ret: 0,
            dspgptr: 0,
            n_regev: 0,
            n_ret_dsp_writes: 0,
            n_ret_mcu_writes: 0,
            n_gptr_mcu_writes: 0,
            ctcwcr: 0,
            ct_running: false,
            ct_next: 0,
            n_ct_ticks: 0,
            machine_hz: 0,
            sys_hz: 0,
            ever_unmasked: [0; GROUPS],
            ever_raised: [0; GROUPS],
            sssr: 0,
            sscr: 0,
            swdcr: 0,
            sfs: 0,
            cc1: 0,
            n_mcu_stops: 0,
            n_mcu_deep_stops: 0,
            n_mcu_wakes: 0,
            mcu_stopped_ticks: 0,
            mcu_stopped_at: 0,
            cc2: 0,
            mt_start: TimerStart::default(),
            call: None,
            regev: RegEvents { count: 0, ret: 0 },
            scsb_owed: 0,
            lle: None,
        }
    }

    /// The defaults (one input edge per tick, MTPLR's reset value 0x9F, a 13 MHz system clock) and a power-on reset at
    /// tick 0.
    #[must_use]
    pub fn new() -> Ctsi {
        let mut d = Ctsi::zeroed();
        d.input_period = 1;
        d.mtplr_reset = MTPLR_RESET_DEFAULT;
        d.sys_hz = SYS_HZ_DEFAULT;
        d.reset_at(0);
        d
    }

    /// The block as the machine builds it: [`Ctsi::new`], the configured MTPLR reset value and system clock, a power-on
    /// reset at `now`, then the clock ratio.
    ///
    /// # Errors
    ///
    /// [`InvalidClock`] when the ratio is refused.
    pub fn build(cfg: &CtsiConfig, now: u64) -> Result<Ctsi, InvalidClock> {
        let mut d = Ctsi::new();
        if cfg.mtplr_reset != 0 {
            d.mtplr_reset = cfg.mtplr_reset;
        }
        if cfg.sys_hz != 0 {
            d.sys_hz = cfg.sys_hz;
        }
        d.mt_start = TimerStart(cfg.timer_start_on_reload.then_some(false));
        d.reset_at(now);
        if cfg.machine_hz != 0 {
            d.set_clock(cfg.machine_hz, cfg.timer_hz)?;
        }
        Ok(d)
    }

    /// A reset at tick `now` (every kind is the same): every register to its reset value, the counters and the source
    /// audit cleared; the board facts (the clock ratio, the input period, MTPLR's reset value, the machine and system
    /// clocks) kept. In LLE mode the DSP half stays attached and resets with the block.
    pub fn reset_at(&mut self, now: u64) {
        let mt_start = self.mt_start.0.map(|_| false);
        let keep = (
            self.input_period,
            self.mtplr_reset,
            self.machine_hz,
            self.sys_hz,
            self.clk_m,
            self.clk_in,
        );
        let mut lle = self.lle.take();
        if let Some(h) = lle.as_deref_mut() {
            h.reset();
        }
        *self = Ctsi::zeroed();
        self.mt_start = TimerStart(mt_start);
        self.lle = lle;
        (self.input_period, self.mtplr_reset, self.machine_hz, self.sys_hz) = (keep.0, keep.1, keep.2, keep.3);
        self.clk_m = if keep.4 != 0 { keep.4 } else { 1 };
        self.clk_in = if keep.5 != 0 { keep.5 } else { 1 };
        self.t0 = now;
        self.edges_done = 0;
        self.next_edge = self.edge_at(1);
        self.scc = 0;
        self.ret = RET_RESET;
        self.dspgptr = DSPGPTR_RESET;
        self.cc1 = CC1_RESET;
        self.ctcwcr = CTCWCR_RESET;
        // The prescaler comes up loaded and the counter empty: the calibration measures [D].
        self.mtplr = self.mtplr_reset;
        self.mtpcr = 0;
        // All masked [D]; both nesting depths 0 [S].
        self.mask = [0xFFFF; GROUPS];
        self.immcvr = 0;
        self.fmmcvr = 0;
        self.irq_enabled = true;
        self.fiq_enabled = true;
    }

    /// The edges run on the exact ratio `machine_hz : input_hz` from here, rebased on the last edge taken under the old
    /// ratio, so none is lost or repeated.
    ///
    /// # Errors
    ///
    /// [`InvalidClock`] for a zero or a whole-tick divider outside `1..=u32::MAX`; nothing changes then.
    pub fn set_clock(&mut self, machine_hz: u64, input_hz: u32) -> Result<(), InvalidClock> {
        if input_hz == 0 || machine_hz == 0 {
            return Err(InvalidClock);
        }
        let period = machine_hz / u64::from(input_hz);
        let Ok(period) = u32::try_from(period) else {
            return Err(InvalidClock);
        };
        if period == 0 {
            return Err(InvalidClock);
        }
        self.input_period = period;
        self.machine_hz = machine_hz;
        self.t0 = self.edge_at(self.edges_done);
        self.edges_done = 0;
        self.clk_m = machine_hz;
        self.clk_in = input_hz;
        self.next_edge = self.edge_at(1);
        // LLE mode: the timing engine's quarter bits keep their times on the new clock
        if let Some(h) = self.lle.as_deref_mut() {
            h.tdma.set_clocks(machine_hz, self.sys_hz);
        }
        Ok(())
    }

    /// The exact ratio the edges run on, `(machine_hz, input_hz)`.
    #[must_use]
    pub const fn edge_ratio(&self) -> (u64, u32) {
        (self.clk_m, self.clk_in)
    }

    /// Puts a software reset's command bits back in CTSIARR bits 3:2 after the machine's reset of the UPP, where the
    /// next boot reads its cause.
    pub fn set_reset_cause(&mut self, cmd_bits: u16) {
        self.arr = (self.arr & (0xFFFF ^ ARR_RESET_CMDS)) | (cmd_bits & ARR_RESET_CMDS);
    }
}

regs! {
    /// The CTSI's register table: 45 registers with Nokia's names, the block map's 33 holes reserved (`+0x72..+0xB0`
    /// and `+0x110`), the rest absent. The firmware touches `+0x4A/+0x4C` and `+0x10A/+0x10C`, which read 0 and count
    /// as unknown under the runner's policy; the goldens depend on that.
    pub const REGS: RegTable<Ctsi> = "ctsi" {
        0x0000 CTSIARR       L2 off          rw(Ctsi::arr_rd, Ctsi::arr_wr);
        0x0002 CTSISSSR      L1 off          rw(Ctsi::sssr_rd, Ctsi::sssr_wr);
        0x0004 CTSISSCR      L1 off          rw(Ctsi::sssr_rd, Ctsi::sscr_wr);
        0x0006 CTSISWDCR     L1 off          rw(Ctsi::swdcr_rd, Ctsi::swdcr_wr);
        0x0008 CTSIMCUIMSR1  L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<0>, Ctsi::imsr_wr::<0>);
        0x000A CTSIMCUIMCR1  L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<0>, Ctsi::imcr_wr::<0>);
        0x000C CTSIMCUIMSR2  L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<1>, Ctsi::imsr_wr::<1>);
        0x000E CTSIMCUIMCR2  L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<1>, Ctsi::imcr_wr::<1>);
        0x0010 CTSIMCUIMSR3  L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<2>, Ctsi::imsr_wr::<2>);
        0x0012 CTSIMCUIMCR3  L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<2>, Ctsi::imcr_wr::<2>);
        0x0014 CTSIMCUIMSR4  L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<3>, Ctsi::imsr_wr::<3>);
        0x0016 CTSIMCUIMCR4  L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<3>, Ctsi::imcr_wr::<3>);
        0x0018 CTSIMCUIMSR5  L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<4>, Ctsi::imsr_wr::<4>);
        0x001A CTSIMCUIMCR5  L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<4>, Ctsi::imcr_wr::<4>);
        0x001C CTSIMCUIMSR6  L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<5>, Ctsi::imsr_wr::<5>);
        0x001E CTSIMCUIMCR6  L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<5>, Ctsi::imcr_wr::<5>);
        0x0020 CTSIMCUIMSR7  L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<6>, Ctsi::imsr_wr::<6>);
        0x0022 CTSIMCUIMCR7  L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<6>, Ctsi::imcr_wr::<6>);
        0x0024 CTSIMCUIMMR   L1 warn(0x001F) w(Ctsi::immr_wr);
        0x0026 CTSIMCUIMMCVR L1 off          r(Ctsi::immcvr_rd);
        0x0028 CTSIMCUFMMR   L1 warn(0x001F) w(Ctsi::fmmr_wr);
        0x002A CTSIMCUFMMCVR L1 off          r(Ctsi::fmmcvr_rd);
        0x002C CTSISFSSR     L1 off          rw(Ctsi::sfs_rd, Ctsi::sfs_set);
        0x002E CTSISFSCR     L1 off          rw(Ctsi::sfs_rd, Ctsi::sfs_clr);
        0x0030 CTSIMCUCCSR1  L1 off          rw(Ctsi::cc1_rd, Ctsi::cc1_set);
        0x0032 CTSIMCUCCCR1  L1 off          rw(Ctsi::cc1_rd, Ctsi::cc1_clr);
        0x0034 CTSIMCUCCSR2  L0 off          rw(Ctsi::cc2_rd, Ctsi::cc2_set);
        0x0036 CTSIMCUCCCR2  L0 off          rw(Ctsi::cc2_rd, Ctsi::cc2_clr);
        0x0038 CTSISCCHR     L3 off          r(Ctsi::scchr_rd);
        0x003A CTSISCCLR     L3 off          r(Ctsi::scclr_rd);
        0x0040 CTSIRETHR     L2 warn(0xFFFF) rw(Ctsi::rethr_rd, Ctsi::rethr_wr);
        0x0042 CTSIRETLR     L2 warn(0x000F) rw(Ctsi::retlr_rd, Ctsi::retlr_wr);
        0x0072 reserved;
        0x0074 reserved;
        0x0076 reserved;
        0x0078 reserved;
        0x007A reserved;
        0x007C reserved;
        0x007E reserved;
        0x0080 reserved;
        0x0082 reserved;
        0x0084 reserved;
        0x0086 reserved;
        0x0088 reserved;
        0x008A reserved;
        0x008C reserved;
        0x008E reserved;
        0x0090 reserved;
        0x0092 reserved;
        0x0094 reserved;
        0x0096 reserved;
        0x0098 reserved;
        0x009A reserved;
        0x009C reserved;
        0x009E reserved;
        0x00A0 reserved;
        0x00A2 reserved;
        0x00A4 reserved;
        0x00A6 reserved;
        0x00A8 reserved;
        0x00AA reserved;
        0x00AC reserved;
        0x00AE reserved;
        0x00B0 reserved;
        0x00B8 CTSIIIDR1     L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<0>, Ctsi::iidr_wr::<0>);
        0x00BA CTSIIIDR2     L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<1>, Ctsi::iidr_wr::<1>);
        0x00FE CTSIDSPGPTR   L1 off          rw(Ctsi::dspgptr_rd, Ctsi::dspgptr_wr);
        0x0100 CTSIIIDR3     L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<2>, Ctsi::iidr_wr::<2>);
        0x0102 CTSIIIDR4     L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<3>, Ctsi::iidr_wr::<3>);
        0x0104 CTSIIIDR5     L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<4>, Ctsi::iidr_wr::<4>);
        0x0106 CTSIIIDR6     L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<5>, Ctsi::iidr_wr::<5>);
        0x0108 CTSIIIDR7     L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<6>, Ctsi::iidr_wr::<6>);
        0x010E CTSICTCWCR    L2 warn(0x3FFF) rw(Ctsi::ctcwcr_rd, Ctsi::ctcwcr_wr);
        0x0110 reserved;
        0x0112 CTSIMTPCR     L3 off          r(Ctsi::mtpcr_rd);
        0x0114 CTSIMTPLR     L3 warn(0xFFFF) rw(Ctsi::mtplr_rd, Ctsi::mtplr_wr);
        0x0116 CTSIMTCR      L3 off          r(Ctsi::mtcr_rd);
        0x0118 CTSIMTITR     L3 warn(0xFFFF) rw(Ctsi::mtitr_rd, Ctsi::mtitr_wr);
    }
}

impl Device for Ctsi {
    const FIDELITY: Fidelity = Fidelity {
        device: "ctsi",
        rung: Rung::L2,
        target: Rung::L3,
    };

    /// The block alone ([`Ctsi::read_with`] with nothing wired).
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.read_with(a, fx, &mut ())
    }

    /// The block alone ([`Ctsi::write_with`] with nothing wired).
    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        self.write_with(a, v, fx, &mut ());
    }

    /// Side-effect free. The four registers that need the time (MTPCR, MTCR, SCCHR, SCCLR) answer `None`;
    /// [`Ctsi::peek_at`] takes a time.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        match off {
            MTPCR | MTCR | SCCHR | SCCLR => None,
            _ => Some(self.peek_at(off, 0)),
        }
    }

    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        self.reset_at(cx.now);
    }
}

impl Timed for Ctsi {
    fn next_due(&self) -> Time {
        clock::time(self.tick_due())
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.tick(clock::ticks(now), &mut cx.fx, &mut ());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_the_recorded_one() {
        let (mut regs, mut holes) = (0, 0);
        for off in (0..SIZE).step_by(2) {
            match REGS.slot(off) {
                Some(ngfxe_emu_bus::Slot::Reg(_)) => regs += 1,
                Some(ngfxe_emu_bus::Slot::Reserved) => holes += 1,
                _ => {}
            }
        }
        assert_eq!((regs, holes), (45, 33));
        assert_eq!(NREGS, 151);
    }

    #[test]
    fn source_runs_expand_to_92() {
        let lo = (0..0x18).filter(|&id| src_lookup(id).is_some()).count();
        let hi = (IRQ_ID_OFFSET..IRQ_AMOUNT)
            .filter(|&id| src_lookup(id).is_some())
            .count();
        assert_eq!((lo as u32, hi as u32), (SOURCES_LO, SOURCES_HI));
        assert_eq!(src_lookup(0x435), Some((5, 0)));
        assert_eq!(src_lookup(0x434), Some((5, 2)));
    }

    #[test]
    fn unknown_source_line_is_the_recorded_one() {
        assert_eq!(
            alloc::format!("{}", UnknownSource(0x500)),
            "[ctsi] raise of int_id 0x500, which is in neither descriptor table (valid: 0x000-0x017, 0x400-0x443)"
        );
    }
}
