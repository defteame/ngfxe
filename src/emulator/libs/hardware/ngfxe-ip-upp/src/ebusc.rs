// SPDX-License-Identifier: MPL-2.0

//! The External Bus Controller at `0x0600C000`: the flash and external-RAM chip selects, their configuration, the flash
//! write enable and the bus-error status, in thirteen 16-bit registers (`+0x00..+0x18`). State section `upp.ebusc`.
//!
//! Names and offsets are Nokia's block map \[C\]; the firmware's data-abort dump table names "ebusc.EBCAESR" itself.
//! The firmware writes \[C\] (every access site, both RH-20 builds, and the x86 twin of the flash driver):
//! - `hw_init`'s RAM probe verdict into EBCRCR;
//! - `hw_conf`'s per-vendor NOR script (EBCFCR, EBCFWR, …), then EBCAPR, EBCPCR, EBCFWER and `EBCFCR |= 0x20`;
//! - `EBCFWER <- 0x0100 << dev` … `EBCFWER <- 0x0001 << dev` around every flash command (about 1,900 writes);
//! - `hw_abort`'s W1C clear of EBCAESR.
//!
//! It reads only EBCFCR (once, the RMW) and EBCAESR (the clears) \[C\], so no reset value is observable.
//!
//! The registers are latches whose L1c contract is the union of the values the corpus writes, with three behaviours.
//! EBCFWER is six two-state fields as set/clear pairs (bit 8+n turns field n ON, bit n OFF) \[D\], from the driver's use
//! (ESIM models the same \[S\]). EBCAESR is write-one-to-clear \[D\], and nothing sets it: bus-error detection is in its
//! known-limitations row (`ngfxe-ip-upp::EBUSC`). The rest are plain latches with no effect. A write to a register no
//! measured build writes is announced once on stderr. Reset values are 0, except the two pair registers (EBCFWER fields
//! 0-4 off and 5 on, EBCPSR 1), from ESIM's table \[S\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Stream, Width};

/// The block's base \[C\].
pub const BASE: u32 = 0x0600_C000;
/// The block's window in bytes \[C\].
pub const SPAN: u32 = 0x1A;
/// Halfword slots.
pub const NREGS: usize = (SPAN >> 1) as usize;

/// `EBCFCR`: flash configuration.
pub const FCR: u32 = 0x00;
/// `EBCFWR`: flash wait states.
pub const FWR: u32 = 0x02;
/// `EBCPSR`.
pub const PSR: u32 = 0x04;
/// `EBCFWER`: flash write enable (pairs).
pub const FWER: u32 = 0x06;
/// `EBCRCR`: external RAM configuration. The RAM probe sets bit 5 (`0x0020`) when `0x03000000` did not hold its pattern
/// \[C\]; its effect on the bus is \[U\].
pub const RCR: u32 = 0x08;
/// `EBCDFPAOR`.
pub const DFPAOR: u32 = 0x0A;
/// `EBCDFDAOR`.
pub const DFDAOR: u32 = 0x0C;
/// `EBCAESR`: abort/error status, W1C.
pub const AESR: u32 = 0x0E;
/// `EBCAABR0`.
pub const AABR0: u32 = 0x10;
/// `EBCAABR1`.
pub const AABR1: u32 = 0x12;
/// `EBCAPR`.
pub const APR: u32 = 0x14;
/// `EBCPCR`.
pub const PCR: u32 = 0x16;
/// `EBCBSR`.
pub const BSR: u32 = 0x18;

/// The number of EBCFWER's fields.
pub const FWE_FIELDS: usize = 6;
/// Their mask.
pub const FWE_MASK: u8 = 0x3F;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section leaf (`upp.ebusc` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("ebusc", STATE_VERSION);

/// The registers no RH-20 build writes: a write there is news, announced once.
const QUIET_MASK: u16 = (1 << (PSR >> 1)) | (1 << (DFPAOR >> 1)) | (1 << (DFDAOR >> 1)) | (1 << (BSR >> 1));

const NAMES: [&str; NREGS] = [
    "EBCFCR",
    "EBCFWR",
    "EBCPSR",
    "EBCFWER",
    "EBCRCR",
    "EBCDFPAOR",
    "EBCDFDAOR",
    "EBCAESR",
    "EBCAABR0",
    "EBCAABR1",
    "EBCAPR",
    "EBCPCR",
    "EBCBSR",
];

/// EBUSC.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "e->")]
pub struct Ebusc {
    /// Every register as a latch, indexed `off >> 1`; EBCFWER's slot holds only bits 6/7/14/15 as written, and
    /// EBCAESR's the status bits.
    #[state]
    pub reg: [u16; NREGS],
    /// EBCFWER: bit n set = field n ON.
    #[state]
    pub fwe_on: u8,
    /// Reads per slot (accounting; survives a reset).
    #[state]
    pub n_rd: [u64; NREGS],
    /// Writes per slot.
    #[state]
    pub n_wr: [u64; NREGS],
    /// OFF -> ON transitions per field.
    #[state]
    pub n_fwe_on: [u64; FWE_FIELDS],
    /// ON -> OFF transitions per field.
    #[state]
    pub n_fwe_off: [u64; FWE_FIELDS],
    /// EBCAESR writes that cleared at least one status bit.
    #[state]
    pub n_aesr_cleared: u64,
    /// Quiet registers written (each announced once).
    #[state]
    pub unknown_written: u16,
}

impl Default for Ebusc {
    fn default() -> Self {
        Ebusc::new()
    }
}

impl Ebusc {
    /// A new block, its power-on reset included.
    #[must_use]
    pub const fn new() -> Ebusc {
        let mut e = Ebusc {
            reg: [0; NREGS],
            fwe_on: 0,
            n_rd: [0; NREGS],
            n_wr: [0; NREGS],
            n_fwe_on: [0; FWE_FIELDS],
            n_fwe_off: [0; FWE_FIELDS],
            n_aesr_cleared: 0,
            unknown_written: 0,
        };
        e.reset_regs();
        e
    }

    /// Every latch 0, then ESIM's pair states \[S\]: EBCFWER field 5 ON, EBCPSR 1.
    const fn reset_regs(&mut self) {
        self.reg = [0; NREGS];
        self.fwe_on = 0x20;
        self.reg[(PSR >> 1) as usize] = 0x0001;
    }

    /// Count, and announce a quiet register's first write.
    fn note_write(&mut self, off: u32, v: u32, a: &Access, fx: &mut Effects) {
        let i = (off >> 1) as usize;
        self.n_wr[i] += 1;
        let bit = 1u16 << i;
        if QUIET_MASK & bit != 0 && self.unknown_written & bit == 0 {
            self.unknown_written |= bit;
            fx.print(
                Stream::Stderr,
                format_args!(
                    "EBUSC    {} (+0x{:02X}) <- 0x{:04X} at pc=0x{:08X}: no measured firmware build writes this \
                     register; stored, its effect on the bus is [U]",
                    NAMES[i],
                    off,
                    v & 0xFFFF,
                    a.origin.pc
                ),
            );
        }
    }

    /// A plain latch's read: the register at the access's offset, counted.
    fn rd_latch(&mut self, a: &Access, _: &mut Effects) -> u32 {
        let i = (a.off >> 1) as usize;
        self.n_rd[i] += 1;
        u32::from(self.reg[i])
    }

    /// A plain latch's write: counted and noted at the register's even offset, then latched.
    fn wr_latch(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.note_write(a.off & !1, v, a, fx);
        self.reg[(a.off >> 1) as usize] = v as u16;
    }

    /// EBCFWER as a read returns it: ON fields in the high byte, OFF fields in the low byte, bits 6/7/14/15 as last
    /// written. The encoding is ESIM's \[S\]; the firmware never reads it.
    #[must_use]
    const fn fwer_value(&self) -> u16 {
        let other = self.reg[(FWER >> 1) as usize] & 0xC0C0;
        other | ((self.fwe_on as u16) << 8) | (!self.fwe_on & FWE_MASK) as u16
    }

    /// Is EBCFWER field `field` ON (write-enabled)?
    #[must_use]
    pub const fn fwe(&self, field: u32) -> bool {
        (field as usize) < FWE_FIELDS && (self.fwe_on >> field) & 1 != 0
    }

    fn rd_fwer(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_rd[(FWER >> 1) as usize] += 1;
        u32::from(self.fwer_value())
    }

    /// A field neither half names is left alone. A write naming both halves of one field (neither build does) turns it
    /// OFF, as ESIM's formula does \[S\].
    fn wr_fwer(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.note_write(FWER, v, a, fx);
        let on = ((v >> 8) as u8) & FWE_MASK;
        let off = (v as u8) & FWE_MASK;
        let was = self.fwe_on;
        let now = (was | on) & !off;
        for n in 0..FWE_FIELDS {
            let b = 1u8 << n;
            if was & b == 0 && now & b != 0 {
                self.n_fwe_on[n] += 1;
            }
            if was & b != 0 && now & b == 0 {
                self.n_fwe_off[n] += 1;
            }
        }
        self.fwe_on = now;
        // Bits 6/7/14/15 belong to no field: kept as written, as ESIM's OR does.
        let i = (FWER >> 1) as usize;
        self.reg[i] = (self.reg[i] & 0x3F3F) | ((v & 0xC0C0) as u16);
    }

    fn rd_aesr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_rd[(AESR >> 1) as usize] += 1;
        u32::from(self.reg[(AESR >> 1) as usize])
    }

    /// Write-one-to-clear \[D\]: the firmware writes back what it read, as it does for BRAIN's MIfAbortIdR/IdR1 beside
    /// it.
    fn wr_aesr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.note_write(AESR, v, a, fx);
        let i = (AESR >> 1) as usize;
        let was = self.reg[i];
        self.n_aesr_cleared += u64::from(was & (v as u16) != 0);
        self.reg[i] = was & !(v as u16);
    }

    /// The block's report: two lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let wr: u64 = self.n_wr.iter().fold(0u64, |a, &n| a.wrapping_add(n));
        writeln!(
            f,
            "ebusc     FCR=0x{:04X} FWR=0x{:04X} RCR=0x{:04X} APR=0x{:04X} PCR=0x{:04X}  FWER=0x{:04X}  writes={}",
            self.reg[(FCR >> 1) as usize],
            self.reg[(FWR >> 1) as usize],
            self.reg[(RCR >> 1) as usize],
            self.reg[(APR >> 1) as usize],
            self.reg[(PCR >> 1) as usize],
            self.fwer_value(),
            wr
        )?;
        writeln!(
            f,
            "ebusc     flash write-enable brackets: dev0 on={} off={}, dev1 on={} off={}; EBCAESR clears with a bit set={}",
            self.n_fwe_on[0], self.n_fwe_off[0], self.n_fwe_on[1], self.n_fwe_off[1], self.n_aesr_cleared
        )
    }
}

regs! {
    /// The table. `legal_mask` is the union of the values either RH-20 build writes; 0 is no contract (a quiet
    /// register, or EBCAESR, where any status bit may be written back).
    pub const REGS: RegTable<Ebusc> = "EBUSC" {
        0x00 EBCFCR    L1 warn(0xDC21) rw(Ebusc::rd_latch, Ebusc::wr_latch);
        0x02 EBCFWR    L1 warn(0x22A6) rw(Ebusc::rd_latch, Ebusc::wr_latch);
        0x04 EBCPSR    L0 off          rw(Ebusc::rd_latch, Ebusc::wr_latch);
        0x06 EBCFWER   L1 warn(0x330F) rw(Ebusc::rd_fwer, Ebusc::wr_fwer);
        0x08 EBCRCR    L1 warn(0x0023) rw(Ebusc::rd_latch, Ebusc::wr_latch);
        0x0A EBCDFPAOR L0 off          rw(Ebusc::rd_latch, Ebusc::wr_latch);
        0x0C EBCDFDAOR L0 off          rw(Ebusc::rd_latch, Ebusc::wr_latch);
        0x0E EBCAESR   L0 off          rw(Ebusc::rd_aesr, Ebusc::wr_aesr);
        0x10 EBCAABR0  L1 warn(0x1300) rw(Ebusc::rd_latch, Ebusc::wr_latch);
        0x12 EBCAABR1  L1 warn(0x1300) rw(Ebusc::rd_latch, Ebusc::wr_latch);
        0x14 EBCAPR    L1 warn(0x225D) rw(Ebusc::rd_latch, Ebusc::wr_latch);
        0x16 EBCPCR    L1 warn(0x040F) rw(Ebusc::rd_latch, Ebusc::wr_latch);
        0x18 EBCBSR    L0 off          rw(Ebusc::rd_latch, Ebusc::wr_latch);
    }
}

impl Device for Ebusc {
    // Its known-limitations row is `ngfxe-ip-upp::EBUSC` (wait states, write enable, bus errors).
    const FIDELITY: Fidelity = Fidelity {
        device: "EBUSC",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        REGS.write(self, a, value, fx);
    }

    /// The read without the accounting.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        if (off >> 1) as usize >= NREGS {
            return Some(0);
        }
        Some(u32::from(if off == FWER {
            self.fwer_value()
        } else {
            self.reg[(off >> 1) as usize]
        }))
    }

    /// Resets the latches and the pair states; the counts survive.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_regs();
    }
}
