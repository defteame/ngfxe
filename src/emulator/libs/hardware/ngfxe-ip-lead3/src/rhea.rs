// SPDX-License-Identifier: MPL-2.0

//! The RHEA bridge: the Lead3 megacell's peripheral-bus controller at DSP ports `0x0000`–`0x0006` (MCU `0x06000000`,
//! `o = 2p`), as named, logged latches. Of the domains its idle configuration stops, only the CPU domain is modelled,
//! by the core (`ngfxe-cpu-c55x`'s `unit::p::intr`); the DSPPLL's relock after an idle that stopped the clock generator
//! would be another \[S\].
//!
//! Names \[C: name and offset\]: Nokia's ESIM list (block `RHEA`) gives `RHEA_CMR` `+0x00`, `RHEA_ICR` `+0x02`,
//! `RHEA_ISTR` `+0x04` and `RHEA_PESR1..4` `+0x06..+0x0C`. Identity \[D\]: the size equals ESIM's `RHEA`, 14 bytes,
//! unique both ways. The names agree with TI's C55x map, where the idle configuration register is I/O `0x0001` and its
//! status `0x0002` (SPRS076, the C5510) \[C:doc; the analogy \[S\]\]; `RHEA_ICR` and `RHEA_ISTR` sit at ports `0x0001`
//! and `0x0002`.
//!
//! The DSP's use \[C\]: the reset handler's first I/O access writes `RHEA_CMR` (the 20th instruction on every build:
//! 04.08 `0x82FEB4`, RM-37 03.10 `0x82AB64`). `main` and the idle routine write `RHEA_ICR` 12 times and read it twice
//! in reached code, with `0x1F`, `0x0F`, `0x0A` and 0 around `IDLE`. The core reads ICR as `IDLE` executes, and its CPU
//! domain, bit 0, decides whether the core idles. The MCU never reaches the block \[C\].
//!
//! `RHEA_ISTR` reads its latch \[S: TI's shows ICR's domains once idle; the UPP's firmware never reads it\]; on TIKU,
//! whose A-DSP waits on it, it follows ICR ([`tiku`]). Reset values are 0 \[S\]. On the UPP node `0x06000000` is a
//! scratch block in HLE mode; LLE mode puts this device there, and the RHEA bus places it at port 0 with the other
//! blocks.

pub mod tiku;

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};

use crate::latches::{SideLatches, kind};

/// The DSP's first port of the block.
pub const PORT: u16 = 0x0000;
/// The block's first MCU byte \[C\] (the firmware's access-control table). It is also the RHEA bus's base in the UPP
/// blocks' crate (`ngfxe_ip_upp::lle::RHEA_BASE`, a sibling this crate may not reach); `ngfxe-node-upp` holds the two
/// equal.
pub const MCU_BASE: u32 = 0x0600_0000;
/// Its window \[C\].
pub const SIZE: u32 = 0x00E;
/// Halfword slots.
pub const NREGS: usize = (SIZE / 2) as usize;
/// `RHEA_CMR`'s offset.
pub const CMR: u32 = 0x00;
/// `RHEA_ICR`'s offset: the idle configuration.
pub const ICR: u32 = 0x02;
/// `RHEA_ISTR`'s offset.
pub const ISTR: u32 = 0x04;
/// The section's leaf (`lead3.rhea` on the UPP node, LLE mode only, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lead3.rhea", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 1;

/// The RHEA bridge: the megacell's two-sided latches.
pub type Rhea = SideLatches<{ kind::RHEA }, NREGS>;

impl Rhea {
    /// How many of the DSP's clock cycles an access of the DSP to port `port` holds it beyond an instruction's own
    /// cycle, by the wait states its program has set in `RHEA_CMR`.
    ///
    /// The register's fields \[C:doc; the Lead3's the same \[S\]\]: TI's guide to the OMAP5910's DSP subsystem
    /// (SPRU890A §8.5, §8.7.2, its name and its I/O address 0 too) has the bridge put 0 to 7 wait states into each
    /// strobe, a strobe with none being two DSP cycles long: bits 8–6 (`ACCESS_FACTOR1`) for the peripherals, bits 5–3
    /// (`ACCESS_FACTOR0`) for the bridge's own registers. What the programs write fits them \[C:fw\]: the 7610's and the
    /// 6600's `0xFF20` (4 and 4), the UPP builds' `0xFF18` and `0xFF30` (4 for the peripherals in all). That the core
    /// stands for the strobe, at a write too, and for nothing more is \[S\].
    #[must_use]
    pub const fn access_cycles(&self, port: u16) -> u32 {
        let cmr = self.reg[(CMR >> 1) as usize];
        let own = port.wrapping_sub(PORT) < NREGS as u16;
        let waits = (cmr >> if own { 3 } else { 6 }) & 7;
        waits as u32 + 1
    }

    /// `RHEA_ICR` as last written: the idle configuration.
    #[must_use]
    pub const fn icr(&self) -> u16 {
        self.reg[(ICR >> 1) as usize]
    }

    /// One report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "rhea       CMR=0x{:04X} ICR=0x{:04X} ISTR=0x{:04X}; the DSP's writes CMR {} ICR {}, reads ICR {}; the \
             MCU's accesses {}",
            self.reg[0],
            self.reg[1],
            self.reg[2],
            self.n_wr[0][1],
            self.n_wr[1][1],
            self.n_rd[1][1],
            self.n_rd.iter().chain(self.n_wr.iter()).map(|c| c[0]).sum::<u64>()
        )
    }
}

regs! {
    /// The bridge's registers (ESIM's names \[C\]): latches for both masters.
    pub const REGS: RegTable<Rhea> = "RHEA" {
        0x00 RHEA_CMR   L0 off rw(Rhea::rd, Rhea::wr);
        0x02 RHEA_ICR   L0 off rw(Rhea::rd, Rhea::wr);
        0x04 RHEA_ISTR  L0 off rw(Rhea::rd, Rhea::wr);
        0x06 RHEA_PESR1 L0 off rw(Rhea::rd, Rhea::wr);
        0x08 RHEA_PESR2 L0 off rw(Rhea::rd, Rhea::wr);
        0x0A RHEA_PESR3 L0 off rw(Rhea::rd, Rhea::wr);
        0x0C RHEA_PESR4 L0 off rw(Rhea::rd, Rhea::wr);
    }
}

impl Device for Rhea {
    // latches; only the CPU domain stops at IDLE
    const FIDELITY: Fidelity = Fidelity {
        device: "RHEA",
        rung: Rung::L0,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        REGS.write(self, a, value, fx);
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(u32::from(self.latch(off)))
    }

    /// The UPP reset: the latches to 0 \[S\]; the counters stay.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.clear();
    }
}
