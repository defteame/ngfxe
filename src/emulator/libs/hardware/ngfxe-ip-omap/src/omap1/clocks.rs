// SPDX-License-Identifier: MPL-2.0

//! The clock manager ([`Clkm`], [`CLKM_BASE`]) and the MPU's PLL ([`Dpll`], [`DPLL1_BASE`]) \[C:doc: SPRU678A\].
//!
//! DPLL1 makes the chip's fast clock from the 12 MHz reference: `PLL_MULT / (PLL_DIV + 1)` of it while locked, the
//! reference over `BYPASS_DIV`'s divider otherwise. `ARM_CKCTL` divides that clock for the MPU, the traffic controller,
//! the DSP, the LCD controller and the peripherals, and chooses the MPU timers' clock. `ARM_IDLECT2` turns clocks on
//! and off, `ARM_IDLECT1` says which stand while the MPU idles, and its `SETARM_IDLE` puts the MPU to sleep until an
//! interrupt. `ARM_RSTCT1` resets the MPU, the DSP or the chip, and `ARM_SYSST` says what reset the chip last
//! \[C:doc: tables 6 to 15\].
//!
//! The MPU idles while `SETARM_IDLE` stands and from a wait-for-interrupt instruction to its interrupt \[C:doc: §3.2.1,
//! table 10\]. Of `ARM_IDLECT1`'s clocks the MPU timers' stands then, where `IDLTIM_ARM` is set; the bits for the others
//! are kept.
//!
//! The lock comes with the write that asks for it: the PLL's lock time is not counted, nor the clock's bypass during
//! it. In its three clocking schemes the chip runs all its domains from DPLL1, the one scheme the firmware sets
//! (`CLOCK_SELECT` 2) among them; the schemes' handshakes are not counted.
//!
//! A write that changes a clock, a reset or the MPU's sleep leaves the node [`Orders`] to carry out.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};

/// The clock manager's base \[C:doc: SPRU678A table 5\].
pub const CLKM_BASE: u32 = 0xFFFE_CE00;
/// DPLL1's base \[C:doc: SPRU678A §5\].
pub const DPLL1_BASE: u32 = 0xFFFE_CF00;
/// Either block's window.
pub const SIZE: u32 = 0x100;

/// `ARM_CKCTL`.
pub const CKCTL: u32 = 0x00;
/// `ARM_IDLECT1`.
pub const IDLECT1: u32 = 0x04;
/// `ARM_IDLECT2`.
pub const IDLECT2: u32 = 0x08;
/// `ARM_EWUPCT`.
pub const EWUPCT: u32 = 0x0C;
/// `ARM_RSTCT1`.
pub const RSTCT1: u32 = 0x10;
/// `ARM_RSTCT2`.
pub const RSTCT2: u32 = 0x14;
/// `ARM_SYSST`.
pub const SYSST: u32 = 0x18;

/// `ARM_CKCTL`'s `EN_DSPCK`: the DSP's clock runs \[C:doc: SPRU890A §12.2\].
pub const EN_DSPCK: u16 = 1 << 13;
/// `ARM_CKCTL`'s `ARM_TIMXO`: the MPU timers run from DPLL1, else from the reference.
pub const ARM_TIMXO: u16 = 1 << 12;
/// `ARM_IDLECT1`'s `SETARM_IDLE`: the MPU sleeps.
pub const SETARM_IDLE: u16 = 1 << 11;
/// `ARM_IDLECT1`'s `IDLTIM_ARM`: the MPU timers' clock stands while the MPU idles.
pub const IDLTIM_ARM: u16 = 1 << 9;
/// `ARM_IDLECT2`'s enables.
pub mod enable {
    /// The watchdog's as a timer.
    pub const WDTCK: u16 = 1 << 0;
    /// The 32 kHz timer's registers and the reference clock of the peripherals.
    pub const XORPCK: u16 = 1 << 1;
    /// The peripheral clock.
    pub const PERCK: u16 = 1 << 2;
    /// The LCD controller's.
    pub const LCDCK: u16 = 1 << 3;
    /// The MPUI's.
    pub const APICK: u16 = 1 << 6;
    /// The MPU timers'.
    pub const TIMCK: u16 = 1 << 7;
    /// The GPIO's.
    pub const GPIOCK: u16 = 1 << 9;
}
/// `ARM_RSTCT1`'s `ARM_RST`.
pub const ARM_RST: u16 = 1 << 0;
/// `ARM_RSTCT1`'s `DSP_EN`: the DSP runs.
pub const DSP_EN: u16 = 1 << 1;
/// `ARM_RSTCT1`'s `DSP_RST`: the DSP's port and configuration are out of reset.
pub const DSP_RST: u16 = 1 << 2;
/// `ARM_RSTCT1`'s `SW_RST`.
pub const SW_RST: u16 = 1 << 3;
/// `ARM_RSTCT2`'s `PER_EN`: the MPU's peripherals are out of reset.
pub const PER_EN: u16 = 1 << 0;

/// `ARM_SYSST`'s reset causes and the DSP's idle bit.
pub mod status {
    /// The DSP's watchdog reset the chip.
    pub const DSP_WDRST: u16 = 1 << 0;
    /// Software did.
    pub const GLOB_SWRST: u16 = 1 << 1;
    /// The MPU's watchdog did.
    pub const ARM_WDRST: u16 = 1 << 2;
    /// The MPU was reset.
    pub const ARM_MCRST: u16 = 1 << 3;
    /// The reset pin did.
    pub const EXT_RST: u16 = 1 << 4;
    /// The power came on.
    pub const POR: u16 = 1 << 5;
    /// The DSP is in its global idle.
    pub const IDLE_DSP: u16 = 1 << 6;
    /// The causes, which a 0 written clears.
    pub const CAUSES: u16 = 0x3F;
    /// `CLOCK_SELECT`.
    pub const CLOCK_SELECT: u16 = 0x3800;
}

/// What a write asked of the node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Orders(u8);

impl Orders {
    /// Nothing.
    pub const NONE: Orders = Orders(0);
    /// A clock's rate or gate changed.
    pub const CLOCKS: Orders = Orders(1 << 0);
    /// The MPU sleeps until an interrupt.
    pub const SLEEP: Orders = Orders(1 << 1);
    /// The DSP's resets changed.
    pub const DSP: Orders = Orders(1 << 2);
    /// The peripherals' reset changed.
    pub const PERIPHERALS: Orders = Orders(1 << 3);
    /// The MPU is reset, nothing else.
    pub const RESET_MPU: Orders = Orders(1 << 4);
    /// The chip is reset.
    pub const RESET_CHIP: Orders = Orders(1 << 5);

    /// Whether every order of `o` is given.
    #[must_use]
    pub const fn has(self, o: Orders) -> bool {
        self.0 & o.0 == o.0
    }

    const fn with(self, o: Orders, when: bool) -> Orders {
        if when { Orders(self.0 | o.0) } else { self }
    }
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The clock manager's section leaf.
pub const CLKM_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("clkm", STATE_VERSION);
/// The PLL's.
pub const DPLL_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("dpll", STATE_VERSION);

/// The clock manager.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "c->")]
pub struct Clkm {
    /// `ARM_CKCTL`.
    #[state]
    pub ckctl: u16,
    /// `ARM_IDLECT1`; `SETARM_IDLE` stands while the MPU sleeps.
    #[state]
    pub idlect1: u16,
    /// `ARM_IDLECT2`.
    #[state]
    pub idlect2: u16,
    /// `ARM_EWUPCT`.
    #[state]
    pub ewupct: u16,
    /// `ARM_RSTCT1`: `DSP_EN` and `DSP_RST`; the two that reset the MPU read 0.
    #[state]
    pub rstct1: u16,
    /// `ARM_RSTCT2`.
    #[state]
    pub rstct2: u16,
    /// `ARM_SYSST` but its `IDLE_DSP`.
    #[state]
    pub sysst: u16,
    /// Whether the DSP is in its global idle: the node's to say.
    #[state]
    pub dsp_idle: bool,
    /// What the last write asked.
    #[skip(transient)]
    owed: Orders,
}

impl Default for Clkm {
    fn default() -> Self {
        Clkm::new()
    }
}

impl Clkm {
    /// The clock manager at power-on \[C:doc: SPRU678A table 5's reset values\].
    #[must_use]
    pub const fn new() -> Clkm {
        Clkm {
            ckctl: 0x3000,
            idlect1: 0x0400,
            idlect2: 0x0100,
            ewupct: 0x003F,
            rstct1: 0,
            rstct2: 0,
            sysst: status::POR | status::EXT_RST | status::ARM_MCRST,
            dsp_idle: false,
            owed: Orders::NONE,
        }
    }

    /// The divider the two bits at `at` of `ARM_CKCTL` give.
    const fn div(&self, at: u32) -> u32 {
        1 << (self.ckctl >> at & 3)
    }

    /// DPLL1's clocks a peripheral clock.
    #[must_use]
    pub const fn per_div(&self) -> u32 {
        self.div(0)
    }

    /// DPLL1's clocks an LCD clock.
    #[must_use]
    pub const fn lcd_div(&self) -> u32 {
        self.div(2)
    }

    /// DPLL1's clocks an MPU clock.
    #[must_use]
    pub const fn arm_div(&self) -> u32 {
        self.div(4)
    }

    /// DPLL1's clocks a DSP clock.
    #[must_use]
    pub const fn dsp_div(&self) -> u32 {
        self.div(6)
    }

    /// DPLL1's clocks a traffic controller clock.
    #[must_use]
    pub const fn tc_div(&self) -> u32 {
        self.div(8)
    }

    /// Whether `ARM_IDLECT2` turns clock `c` ([`enable`]) on.
    #[must_use]
    pub const fn on(&self, c: u16) -> bool {
        self.idlect2 & c != 0
    }

    /// Whether the MPU timers run from DPLL1.
    #[must_use]
    pub const fn timers_on_dpll(&self) -> bool {
        self.ckctl & ARM_TIMXO != 0
    }

    /// Whether the MPU timers' clock stands while the MPU idles.
    #[must_use]
    pub const fn timers_idle(&self) -> bool {
        self.idlect1 & IDLTIM_ARM != 0
    }

    /// Whether software has put the MPU to sleep.
    #[must_use]
    pub const fn sleeps(&self) -> bool {
        self.idlect1 & SETARM_IDLE != 0
    }

    /// An interrupt woke the MPU.
    pub const fn wake(&mut self) {
        self.idlect1 &= !SETARM_IDLE;
    }

    /// What the last access asked of the node, once.
    pub const fn take_orders(&mut self) -> Orders {
        let o = self.owed;
        self.owed = Orders::NONE;
        o
    }

    /// The registers after the chip was reset for `cause` (one of [`status`]'s): the causes stand until software clears
    /// them \[C:doc: table 15\], the rest is as at power-on.
    pub fn restarted(&mut self, cause: u16) {
        *self = Clkm {
            sysst: self.sysst & status::CAUSES | cause | status::ARM_MCRST,
            ..Clkm::new()
        };
    }

    /// The register at `off`.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        (match off & !3 {
            CKCTL => self.ckctl,
            IDLECT1 => self.idlect1,
            IDLECT2 => self.idlect2,
            EWUPCT => self.ewupct,
            RSTCT1 => self.rstct1,
            RSTCT2 => self.rstct2,
            SYSST => self.sysst | if self.dsp_idle { status::IDLE_DSP } else { 0 },
            _ => 0,
        }) as u32
    }

    fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(self.value(a.off), a)
    }

    fn wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let v = lanes::merge(self.value(a.off), a, v) as u16;
        match a.off & !3 {
            CKCTL => {
                self.ckctl = v & 0x7FFF;
                self.owed = Orders::CLOCKS;
            }
            IDLECT1 => {
                self.idlect1 = v & 0x0FFF;
                self.owed = Orders::NONE.with(Orders::SLEEP, self.sleeps());
            }
            IDLECT2 => {
                self.idlect2 = v & 0x07FF;
                self.owed = Orders::CLOCKS;
            }
            EWUPCT => self.ewupct = v & 0x3F,
            RSTCT1 => self.reset_wr(v),
            RSTCT2 => {
                self.rstct2 = v & PER_EN;
                self.owed = Orders::PERIPHERALS;
            }
            _ => {
                let causes = self.sysst & v & status::CAUSES;
                self.sysst = causes | v & status::CLOCK_SELECT;
                self.owed = Orders::CLOCKS;
            }
        }
    }

    /// `ARM_RSTCT1`: `SW_RST`, or `ARM_RST` with `DSP_EN` 0, resets the chip; `ARM_RST` with `DSP_EN` 1 the MPU alone.
    fn reset_wr(&mut self, v: u16) {
        let chip = v & SW_RST != 0 || v & (ARM_RST | DSP_EN) == ARM_RST;
        let mpu = !chip && v & ARM_RST != 0;
        let was = self.rstct1;
        self.rstct1 = v & (DSP_EN | DSP_RST);
        self.owed = Orders::NONE
            .with(Orders::DSP, self.rstct1 != was)
            .with(Orders::RESET_CHIP, chip)
            .with(Orders::RESET_MPU, mpu);
        if mpu {
            self.sysst |= status::ARM_MCRST;
        }
    }
}

regs! {
    /// The clock manager's registers.
    pub const CLKM_REGS: RegTable<Clkm> = "OMAP1 clock manager" {
        0x00 ARM_CKCTL   L1 off rw(Clkm::rd, Clkm::wr);
        0x04 ARM_IDLECT1 L1 off rw(Clkm::rd, Clkm::wr);
        0x08 ARM_IDLECT2 L1 off rw(Clkm::rd, Clkm::wr);
        0x0C ARM_EWUPCT  L0 off rw(Clkm::rd, Clkm::wr);
        0x10 ARM_RSTCT1  L1 off rw(Clkm::rd, Clkm::wr);
        0x14 ARM_RSTCT2  L1 off rw(Clkm::rd, Clkm::wr);
        0x18 ARM_SYSST   L1 off rw(Clkm::rd, Clkm::wr);
    }
}

impl Device for Clkm {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.clkm`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.clkm",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        CLKM_REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        CLKM_REGS.write(self, a, v, fx);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Some(lanes::peek(self.value(off), off, w))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        *self = Clkm::new();
    }
}

/// `CTL_REG`'s `PLL_ENABLE`.
pub const PLL_ENABLE: u16 = 1 << 4;
/// `CTL_REG`'s `BREAKLN`, 1 while the lock is not lost.
pub const BREAKLN: u16 = 1 << 1;
/// `CTL_REG`'s `LOCK`.
pub const LOCK: u16 = 1 << 0;

/// The PLL.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "p->")]
pub struct Dpll {
    /// `CTL_REG` as written.
    #[state]
    pub ctl: u16,
    /// Whether a write may have changed its clock since the node last asked.
    #[skip(transient)]
    moved: bool,
}

impl Default for Dpll {
    fn default() -> Self {
        Dpll::new()
    }
}

impl Dpll {
    /// The PLL at power-on, in bypass \[C:doc: SPRU678A table 24\].
    #[must_use]
    pub const fn new() -> Dpll {
        Dpll {
            ctl: 0x2000,
            moved: false,
        }
    }

    /// `CTL_REG` as read.
    #[must_use]
    pub const fn value(&self) -> u16 {
        self.ctl | BREAKLN | if self.ctl & PLL_ENABLE != 0 { LOCK } else { 0 }
    }

    /// Its clock as a part of the reference's: (multiplier, divider) \[C:doc: table 25\].
    #[must_use]
    pub const fn ratio(&self) -> (u32, u32) {
        if self.ctl & PLL_ENABLE == 0 {
            return (
                1,
                match self.ctl >> 2 & 3 {
                    0 => 1,
                    1 => 2,
                    _ => 4,
                },
            );
        }
        let mult = (self.ctl >> 7 & 0x1F) as u32;
        (if mult < 2 { 1 } else { mult }, (self.ctl >> 5 & 3) as u32 + 1)
    }

    /// Whether a write may have changed its clock, once.
    pub const fn take_moved(&mut self) -> bool {
        let m = self.moved;
        self.moved = false;
        m
    }

    fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(self.value() as u32, a)
    }

    fn wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.ctl = lanes::merge(u32::from(self.ctl), a, v) as u16 & 0x2FFC;
        self.moved = true;
    }
}

regs! {
    /// The PLL's one register.
    pub const DPLL_REGS: RegTable<Dpll> = "OMAP1 DPLL" {
        0x00 CTL_REG L1 off rw(Dpll::rd, Dpll::wr);
    }
}

impl Device for Dpll {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.dpll`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.dpll",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        DPLL_REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        DPLL_REGS.write(self, a, v, fx);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Some(if off < 4 {
            lanes::peek(u32::from(self.value()), off, w)
        } else {
            0
        })
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        *self = Dpll::new();
    }
}
