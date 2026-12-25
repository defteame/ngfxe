// SPDX-License-Identifier: MPL-2.0

//! The UEM's DBUS target: the companion's registers the DSP reaches over DBUS. "Data transmission between the UEM and
//! the UPP is implemented using two serial busses, DBUS for DSP and CBUS for MCU" (the RH-20 system module manual)
//! \[R\]; DBUS runs at 13 MHz with a bidirectional data line \[R\]; the UEM "supplies the analog TXC and AFC signals to
//! RF section according to the UPP DSP digital control" (the same passage) \[R\]. The CBUS register file
//! ([`crate::Uem`]) is a separate space: nothing the DSP writes here reaches it.
//!
//! What the DSP does on DBUS \[C: every transfer the six builds make in LLE mode, the lab's `rf-traffic`; the DSP's
//! SIO-A routines (A 04.08 `0x01F3D9` writes, `0x01F418` reads) and their callers; MFI's SIO-A is the master,
//! `ngfxe_ip_upp::mfi`\]: a frame names a register in its address's bits 5–1 (bit 0 set for a read) and carries 8 bits
//! for register 1, 16 for every other. The builds write registers 1 (8 bits) and 10–17 at their RF initialisation and
//! around their first windows, and read registers 13 and 15. Each read is part of a read-modify-write or of a save and
//! restore around a sequence of writes (family B `0x8358F4`: bits 7–4 of register 13 replaced, the rest kept;
//! `0x8049B8`: register 15 saved, three registers set, register 15 restored). What the registers are (the AFC and TXC
//! DACs, the RF converters) is \[U\]: no source names them.
//!
//! The model \[S\]: 32 registers of 16 bits, each keeping what the last write left in its bits. A read returns the
//! register, which is what the read-modify-writes and the save-and-restores need. A power-on reset clears the file
//! \[S\]; a UPP reset does not reach it (the UEM keeps running through a UPP reset).
//!
//! LLE mode only: its section is [`SECTION`], which HLE mode never registers, and the UEM's `upp.uem` section is
//! untouched.

use core::fmt;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

/// The section's leaf: the UEM's `dbus` sub-section (LLE mode only).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("uem", "dbus", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 1;
/// Registers on DBUS: the address's bits 5–1.
pub const REGS: usize = 32;

/// Its known-limitations row (`ngfxe-pmic-uem::uem.dbus`): a register file that reads back, correct for what the DSP's
/// code does with it, with no register's analogue effect and no transfer's time.
pub const FIDELITY: Fidelity = Fidelity {
    device: "uem.dbus",
    rung: Rung::L1,
    target: Rung::L2,
};

/// The UEM's DBUS target.
#[derive(Visit, Clone, Debug, PartialEq, Eq, Default)]
pub struct Dbus {
    /// Each register as last written (the transfer's own bits).
    #[state]
    pub regs: [u16; REGS],
    /// A bit per register written.
    #[state]
    pub written: u32,
    /// Writes, per register.
    #[state]
    pub n_writes: [u32; REGS],
    /// Reads, per register.
    #[state]
    pub n_reads: [u32; REGS],
    /// Transfers longer than a register's 16 bits (their data cut to 16).
    #[state]
    pub n_long: u64,
}

impl Dbus {
    /// The file at its power-on reset: every register 0 \[S\].
    #[must_use]
    pub const fn new() -> Dbus {
        Dbus {
            regs: [0; REGS],
            written: 0,
            n_writes: [0; REGS],
            n_reads: [0; REGS],
            n_long: 0,
        }
    }

    /// A power-on reset of the chip: every register 0, as [`Dbus::new`] has them; the counts stay.
    pub const fn power_on(&mut self) {
        self.regs = [0; REGS];
        self.written = 0;
    }

    /// One transfer: `addr` the frame's 6-bit address field (bits 5–1 the register, bit 0 set for a read), `bits` the
    /// data's length, `data` what a write carries. A read's answer; `None` for a write.
    pub fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        let r = usize::from((addr >> 1) & 0x1F);
        if bits > 16 {
            self.n_long = self.n_long.wrapping_add(1);
        }
        let mask = if bits >= 16 { 0xFFFF } else { (1u32 << bits) - 1 };
        if addr & 1 != 0 {
            self.n_reads[r] = self.n_reads[r].wrapping_add(1);
            return Some(u32::from(self.regs[r]) & mask);
        }
        self.n_writes[r] = self.n_writes[r].wrapping_add(1);
        self.written |= 1 << r;
        self.regs[r] = (data & mask) as u16;
        None
    }

    /// Register `reg` as last written, when it has been.
    #[must_use]
    pub const fn reg(&self, reg: u8) -> Option<u16> {
        let r = reg as usize & (REGS - 1);
        if self.written & (1 << r) != 0 {
            Some(self.regs[r])
        } else {
            None
        }
    }

    /// Transfers: writes and reads.
    #[must_use]
    pub fn transfers(&self) -> (u64, u64) {
        let sum = |a: &[u32; REGS]| a.iter().map(|&n| u64::from(n)).sum::<u64>();
        (sum(&self.n_writes), sum(&self.n_reads))
    }

    /// The report line: the transfers and the registers each reached.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        let (w, r) = self.transfers();
        write!(f, "uem.dbus  the UEM's DBUS target: {w} write(s), {r} read(s)")?;
        if self.n_long != 0 {
            write!(f, ", {} longer than 16 bits", self.n_long)?;
        }
        write!(f, "; registers (writes/reads):")?;
        for k in 0..REGS {
            let (nw, nr) = (self.n_writes[k], self.n_reads[k]);
            if nw + nr != 0 {
                write!(f, " {k} {nw}/{nr}")?;
            }
        }
        writeln!(f)
    }
}
