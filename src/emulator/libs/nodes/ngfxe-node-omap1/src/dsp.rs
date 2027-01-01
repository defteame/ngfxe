// SPDX-License-Identifier: MPL-2.0

//! The chip's DSP subsystem beside its core: the blocks only the DSP reaches, its idle domains, its interrupt lines,
//! and its start ([`Side`]). The core runs in [`crate::dsp_run`] on the bus of [`crate::dsp_bus`].
//!
//! **Its start.** The MPU releases the DSP by `ARM_RSTCT1`'s `DSP_EN`, and the DSP's boot ROM reads the boot mode the
//! MPU left in the MPUI's `DSP_BOOT_CONFIG`. The ROM's code is not at hand; what it leaves behind is documented
//! \[C:doc: SPRU890A §12.4, table 105\] and stands in its place ([`Boot`]): in the idle mode every domain idles until
//! the next reset, which `ARM_SYSST`'s `IDLE_DSP` tells the MPU; in the others the stacks are set and the core goes to
//! the mode's address. The ROM's few hundred instructions take no time.
//!
//! **Its interrupts** \[C:doc: SPRS197 table 3-74\]. The second-level handler's FIQ is interrupt 3, the two mailboxes 5
//! and 19, the timers 23, 22 and 8, the watchdog as a timer 13, the DMA's channels 18, 9, 20, 21, 14 and 15. A block
//! that pulses its line moves the line's strobe, so that the core sees each pulse as an edge.

use alloc::format;
use alloc::string::String;

use ngfxe_cpu_c55x::{int_line, strobe};
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::{ClockDomain, Ctx, Effects, IrqInputs, ResetKind, Time, Timed};
use ngfxe_ip_omap::omap1::clocks::DSP_EN;
use ngfxe_ip_omap::omap1::dsp;
use ngfxe_ip_omap::omap1::dsp::dma::{DspDma, DspDmaNets};
use ngfxe_ip_omap::omap1::dsp::intc::DspIntc;
use ngfxe_ip_omap::omap1::dsp::mmu::DspMmu;
use ngfxe_ip_omap::omap1::dsp::timer::DspTimer;
use ngfxe_ip_omap::omap1::latches::{self, DSP_BOOT_CONFIG, Latches};
use ngfxe_ip_omap::omap1::watchdog::{self, Watchdog};
use ngfxe_ip_tiku::hwe::Hwe;

use crate::devs::Devs;
use crate::map::{DSP_CLKM, MPUI};
use crate::wiring::{self, dsp as vector};

/// The subsystem's known-limitations rows.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the boot ROM's documented effect stands in its place, and takes no time; of its words those are known that the
    // phones' speech coders read
    Fidelity {
        device: "dsp-boot",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // its half of the GPIO answers nothing
    Fidelity {
        device: "dsp-ports",
        rung: Rung::L0,
        target: Rung::L1,
    },
];

/// The idle configuration's and status's domains: the memory interface, the cache, the DMA, the core \[C:doc: SPRU890A
/// tables 100 and 101\].
pub const DOMAINS: u16 = 0x27;
/// The core's domain among them.
pub const CPU_DOMAIN: u16 = 1 << 0;
/// The DMA's.
pub const DMA_DOMAIN: u16 = 1 << 1;

/// Where the boot ROM leaves the DSP, by `DSP_BOOT_CONFIG`'s low four bits \[C:doc: SPRU890A table 105\].
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Boot {
    /// The ROM is off: the reset vector is fetched outside.
    Vector,
    /// Every domain idles until the next reset.
    Idle,
    /// The core goes to this byte address.
    Goes(u32),
    /// Reserved.
    Reserved,
}

impl Boot {
    /// The boot of mode `mode`.
    #[must_use]
    pub const fn of(mode: u32) -> Boot {
        match mode & 0xF {
            0 => Boot::Vector,
            1 => Boot::Goes(0x08_0000),
            2 => Boot::Idle,
            3 | 4 => Boot::Reserved,
            5 => Boot::Goes(0x01_0000),
            _ => Boot::Goes(0x02_4000),
        }
    }
}

/// What the DSP does.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Does {
    /// It is held in reset.
    #[default]
    Held = 0,
    /// Its boot ROM put it to idle.
    Rests = 1,
    /// Its core runs.
    Runs = 2,
}

impl Does {
    /// The one numbered `n`; anything else holds.
    #[must_use]
    pub const fn of(n: u8) -> Does {
        match n {
            1 => Does::Rests,
            2 => Does::Runs,
            _ => Does::Held,
        }
    }
}

/// The blocks whose registers are kept, in [`Side::kept`]'s order.
pub static KEPT: [&latches::Block; 4] = [&dsp::EMIF, &dsp::ICACHE, &dsp::INTERFACE, &dsp::UART_SWITCH];

/// The section's version (2: the subsystem's RAM in the DSP's order, whatever the port does).
pub const STATE_VERSION: u32 = 2;
/// The section's leaf: what of the subsystem is no block's own. It reads version 1, whose machine had the RAM as the
/// MPU's port gave it ([`State::given`]).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("dsp", STATE_VERSION).reading_from(1);

/// The DSP subsystem's state that is no block's own.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "s->")]
pub struct State {
    /// What it does ([`Does`]).
    #[state]
    pub does: u8,
    /// `TIPB_CMR`: the bridge's mode.
    #[state]
    pub bridge: u16,
    /// `TIPB_ICR`: the domains the next `IDLE` puts to idle.
    #[state]
    pub icr: u16,
    /// `TIPB_ISTR`: the domains that idle.
    #[state]
    pub istr: u16,
    /// The pulsed lines that have pulsed, a bit an interrupt.
    #[state]
    pub pulsed: u32,
    /// Their strobes.
    #[state]
    pub strobes: u32,
    /// The core waits in `IDLE`, and no line has moved since.
    #[state]
    pub asleep: bool,
    /// The lines as they were when it went to wait.
    #[state]
    pub seen: u64,
    /// Whether the MPU's port exchanges the bytes of its memory's halfwords.
    #[state]
    pub swapped: bool,
    /// Read from version 1 with the port giving values: the RAM read beside it has each halfword's bytes exchanged, until
    /// the machine is whole ([`State::read`]).
    #[skip(transient)]
    pub given: bool,
    /// The reads of its boot ROM's words that are not known, since the machine's start.
    #[state]
    pub rom_gaps: u32,
    /// The instructions it left out because its core does not know what they do, since the machine's start.
    #[state]
    pub left_out: u64,
    /// The first one's address.
    #[state]
    pub left_first: u32,
}

impl State {
    /// Reads or writes the section.
    pub fn read(&mut self, v: &mut dyn ngfxe_emu_core::Visitor) {
        ngfxe_emu_core::Visit::visit(self, v);
        self.given = v.saved_version() == Some(1) && !self.swapped;
    }
}

impl Default for State {
    fn default() -> State {
        State {
            does: Does::Held as u8,
            bridge: 0xFE4D,
            icr: 0,
            istr: 0,
            pulsed: 0,
            strobes: 0,
            asleep: false,
            seen: 0,
            // the port's register exchanges a memory access's bytes out of a reset
            swapped: true,
            given: false,
            rom_gaps: 0,
            left_out: 0,
            left_first: 0,
        }
    }
}

/// The subsystem.
#[derive(Clone)]
pub struct Side {
    /// Its memory management unit, the MPU's to write.
    pub mmu: DspMmu,
    /// The second-level interrupt handler.
    pub level2: DspIntc,
    /// The three timers.
    pub timers: [DspTimer; 3],
    /// The watchdog.
    pub watchdog: Watchdog,
    /// The DMA.
    pub dma: DspDma,
    /// The core's extensions for image and video.
    pub hwe: Hwe,
    /// The events that came for it since it last looked, a bit a line: nothing between two runs.
    pub(crate) asks: u32,
    /// Those of them that came twice.
    pub(crate) twice: u32,
    /// The blocks whose registers are kept, as [`KEPT`] orders them.
    pub kept: [Latches; KEPT.len()],
    /// The rest.
    pub s: State,
    /// Its core's clock, `None` while it stands.
    pub clock: Option<ClockDomain>,
    /// The start of the bundle that runs: the time its accesses have.
    pub at: Time,
    /// ... of the last one, where the fabric notes ([`crate::ahead`]).
    pub(crate) began: Time,
    /// What the ports with no model were asked, for the report.
    pub ports: Ports,
    /// The addresses of the instructions it left out that the log has a line for, [`LEFT_NAMED`] at most: no state, so
    /// a loaded machine's log names them again.
    pub left_named: alloc::vec::Vec<u32>,
}

/// The left-out instructions the log names: a program that has lost its way would fill it.
pub const LEFT_NAMED: usize = 64;

/// The accesses to ports no model answers, by block.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Ports {
    /// Each window's first word, its reads and writes, and the first access's address and word.
    pub windows: alloc::vec::Vec<(u16, u64, u64, u32, u16)>,
}

impl Ports {
    /// An access to `port` by the bundle at `pc`.
    pub fn note(&mut self, port: u16, write: bool, pc: u32) {
        let window = port & !(dsp::port::WINDOW - 1);
        let n = self.windows.iter().position(|w| w.0 == window).unwrap_or_else(|| {
            self.windows.push((window, 0, 0, pc, port));
            self.windows.len() - 1
        });
        let w = &mut self.windows[n];
        let count = if write { &mut w.2 } else { &mut w.1 };
        *count = count.wrapping_add(1);
    }
}

impl Default for Side {
    fn default() -> Side {
        Side::new()
    }
}

impl Side {
    /// The subsystem at power-on, its DSP held.
    #[must_use]
    pub fn new() -> Side {
        let slow = ClockDomain::new(crate::REFERENCE_TICKS * watchdog::CLOCK_DIV, 1).unwrap_or(crate::REFERENCE);
        Side {
            mmu: DspMmu::new(Some(wiring::level1(wiring::l1::DSP_MMU))),
            level2: DspIntc::new(),
            timers: vector::TIMER.map(|n| DspTimer::new(Some(wiring::vector(n)))),
            watchdog: Watchdog::new(slow, Some(wiring::vector(vector::WATCHDOG)), Some(wiring::DSP_BITE)),
            dma: DspDma::new(DspDmaNets {
                channels: vector::DMA.map(|n| Some(wiring::vector(n))),
                bus_error: Some(wiring::vector(vector::BUS_ERROR)),
            }),
            hwe: Hwe::new(),
            asks: 0,
            twice: 0,
            kept: KEPT.map(Latches::new),
            s: State::default(),
            clock: None,
            at: Time::ZERO,
            began: Time::ZERO,
            ports: Ports::default(),
            left_named: alloc::vec::Vec::new(),
        }
    }

    /// The instruction at `pc` is left out: it is counted. Whether the log is to name it, which it does once an address.
    pub(crate) fn leaves_out(&mut self, pc: u32) -> bool {
        if self.s.left_out == 0 {
            self.s.left_first = pc;
        }
        self.s.left_out = self.s.left_out.saturating_add(1);
        let new = self.left_named.len() < LEFT_NAMED && !self.left_named.contains(&pc);
        if new {
            self.left_named.push(pc);
        }
        new
    }

    /// Whether the core executes, or waits in `IDLE` for an interrupt.
    #[must_use]
    pub const fn runs(&self) -> bool {
        self.s.does == Does::Runs as u8 && self.clock.is_some()
    }

    /// Interrupt `n`'s line pulsed.
    pub(crate) fn pulse(&mut self, n: u8) {
        self.s.pulsed |= 1 << n;
        self.s.strobes ^= 1 << n;
    }

    /// Event `line` came for the DMA, which looks before the DSP goes on ([`crate::dsp_run`]).
    pub(crate) const fn ask(&mut self, line: u16) {
        if self.runs() {
            let bit = 1 << (line & 31);
            self.twice |= self.asks & bit;
            self.asks |= bit;
        }
    }

    /// The core's interrupt inputs, `flags` the mailboxes'.
    #[must_use]
    pub fn lines(&self, flags: u8) -> IrqInputs {
        let mut on = u64::from(self.s.pulsed);
        for (n, high) in [
            (vector::LEVEL2, self.level2.out()),
            (vector::MAILBOX[0], flags & 1 != 0),
            (vector::MAILBOX[1], flags & 2 != 0),
        ] {
            if high {
                on |= int_line(n).map_or(0, |l| l.0);
            }
        }
        IrqInputs(on | strobe(IrqInputs(u64::from(self.s.strobes))).0)
    }

    /// The earliest time a block of the DSP's own changes by itself.
    #[must_use]
    pub fn next_due(&self) -> Time {
        self.timers
            .iter()
            .map(Timed::next_due)
            .fold(self.watchdog.next_due().min(self.dma.next_due()), Time::min)
    }

    /// The same with the DMA's channels as [`DspDma::due_with`] has them.
    pub(crate) fn due_with(&self, instead: impl Fn(usize) -> Option<Time>) -> Time {
        self.timers
            .iter()
            .map(Timed::next_due)
            .fold(self.watchdog.next_due().min(self.dma.due_with(instead)), Time::min)
    }

    /// The blocks brought to `t`.
    pub(crate) fn advance(&mut self, t: Time, cx: &mut Ctx) {
        for m in &mut self.timers {
            m.advance(t, cx);
        }
        self.watchdog.advance(t, cx);
        self.dma.advance(t, cx);
    }

    /// The clock the DSP's clock manager gives its timers, and whether its watchdog has one: the reference, or half the
    /// DSP's own by `DSP_CKCTL`'s `TIMXO` \[C:doc: SPRU678A tables 17 to 20\].
    fn sources(&self, ckctl: u32, idlect2: u32) -> (Option<ClockDomain>, bool) {
        /// `DSP_CKCTL`'s `TIMXO`: 0 the reference.
        const TIMXO: u32 = 1 << 8;
        /// `DSP_IDLECT2`'s `EN_TIMCK`.
        const EN_TIMCK: u32 = 1 << 5;
        /// Its `EN_WDTCK`.
        const EN_WDTCK: u32 = 1 << 0;
        let half = self.clock.and_then(|c| {
            let (num, den) = c.ratio();
            ClockDomain::new(num * 2, den)
        });
        let source = if ckctl & TIMXO == 0 {
            Some(crate::REFERENCE)
        } else {
            half
        };
        (source.filter(|_| idlect2 & EN_TIMCK != 0), idlect2 & EN_WDTCK != 0)
    }

    /// The clocks of the DSP's own blocks, from `at` on.
    pub(crate) fn set_clocks(&mut self, ckctl: u32, idlect2: u32, at: Time, fx: &mut Effects) {
        let (timers, watchdog) = self.sources(ckctl, idlect2);
        for m in &mut self.timers {
            m.set_clock(at, timers, fx);
        }
        self.watchdog.set_clocked(at, watchdog, fx);
    }

    /// The same after a load, where the blocks' times are the section's: no time passes.
    pub(crate) fn wire_clocks(&mut self, clock: Option<ClockDomain>, ckctl: u32, idlect2: u32) {
        self.clock = clock;
        let (timers, watchdog) = self.sources(ckctl, idlect2);
        for m in &mut self.timers {
            m.down.clock = timers;
        }
        self.watchdog.clocked = watchdog;
        self.watchdog.wire();
    }

    /// Every block of the DSP's own out of a reset of the DSP at the context's time.
    pub(crate) fn reset(&mut self, cx: &mut Ctx) {
        self.level2.reset_all(cx);
        for m in &mut self.timers {
            ngfxe_emu_bus::Device::reset(m, ResetKind::Block, cx);
        }
        ngfxe_emu_bus::Device::reset(&mut self.watchdog, ResetKind::Block, cx);
        ngfxe_emu_bus::Device::reset(&mut self.dma, ResetKind::Block, cx);
        self.hwe.reset_state();
        (self.asks, self.twice) = (0, 0);
        for m in &mut self.kept {
            ngfxe_emu_bus::Device::reset(m, ResetKind::Block, cx);
        }
        self.s = State {
            swapped: self.s.swapped,
            rom_gaps: self.s.rom_gaps,
            left_out: self.s.left_out,
            left_first: self.s.left_first,
            ..State::default()
        };
    }
}

/// The boot mode the DSP starts in, or would.
#[must_use]
pub fn boot_mode(d: &Devs) -> u32 {
    d.kept[MPUI].get(DSP_BOOT_CONFIG) & 0xF
}

/// The DSP's clock manager's two registers its own blocks run by.
#[must_use]
pub(crate) fn clock_registers(d: &Devs) -> (u32, u32) {
    (d.kept[DSP_CLKM].get(0x00), d.kept[DSP_CLKM].get(0x08))
}

/// The report's lines.
pub(crate) fn lines(d: &Devs, core: Option<&crate::dsp_run::Core>, out: &mut alloc::vec::Vec<String>) {
    let s = &d.side;
    out.push(match Does::of(s.s.does) {
        Does::Held if d.clkm.rstct1 & DSP_EN == 0 => String::from("dsp       in reset"),
        Does::Held => format!("dsp       released in boot mode {}, which is reserved", boot_mode(d)),
        Does::Rests => String::from("dsp       idle, as its boot ROM leaves it"),
        Does::Runs => {
            let (pc, n) = core.map_or((0, 0), |c| (c.regs().pc, c.instret()));
            format!(
                "dsp       pc 0x{pc:06X}, {n} instruction(s){}{}",
                if s.s.asleep { ", waiting for an interrupt" } else { "" },
                if s.mmu.held() {
                    ", held by a fault of its MMU"
                } else {
                    ""
                }
            )
        }
    });
    if s.s.left_out != 0 {
        out.push(format!(
            "dsp       left out an instruction of unknown effect {} time(s), the first at 0x{:06X}",
            s.s.left_out, s.s.left_first
        ));
    }
    if s.s.rom_gaps != 0 {
        out.push(format!(
            "dsp       read {} word(s) of its boot ROM that are not known",
            s.s.rom_gaps
        ));
    }
    if s.dma.n_elements != 0 || s.dma.n_refused != 0 {
        let mut line = String::new();
        let _ = s.dma.report(&mut line);
        out.push(line);
    }
    if s.hwe.n_ops != 0 {
        out.push(format!(
            "dsp       extensions for image and video: {} operation(s), {} of them none of theirs",
            s.hwe.n_ops, s.hwe.n_nops
        ));
    }
    for &(window, reads, writes, pc, port) in &s.ports.windows {
        out.push(format!(
            "dsp       ports 0x{window:04X}: {reads} read(s) {writes} write(s) with no model, the first at 0x{port:04X} \
             by 0x{pc:06X}"
        ));
    }
}
