// SPDX-License-Identifier: MPL-2.0

//! ZOCUS, the battery-current gauge (the TIKU EDGE boards' N120, "ZOCUS-C LM3820" in their parts list): a target of
//! the CBUS master on the power chip's lines, at the device number its board gives (4 on RH-12), clocked by the sleep
//! clock. Its interrupt pin is not connected, so it raises nothing: the firmware polls it. No document describes its
//! registers; what is here is the firmware's own view of them.
//!
//! The registers, as the firmware's driver names them \[C:fw: the 6230's 05.50\]: the driver's two accessors (a
//! read at `0x2B34`, a read-modify-write at `0x2B6E`) take a handle `register << 16 | mask` and look the register up in
//! a 24-row table (`0x7323B8`: each row the width less one and an access code). Ten rows are filled — the rest have no
//! register — and the callers name eight of them by constant:
//!
//! | Register | Width | Access | The callers |
//! |---|---|---|---|
//! | `0x00` | 16 | read | none |
//! | `0x01` | 16 | read, write | bit 6 written 1 when a measurement is set up, then read back: 0 takes the failure path |
//! | `0x02` | 16 | read, write | bit 6 written 0 at the set-up, 1 when a measurement starts |
//! | `0x05` | 16 | read, write | bit 2 the counter's enable: read, cleared and set again to restart it |
//! | `0x0D` | 8 | read, write | the integration period in 50 ms units less one, read back |
//! | `0x0E` | 16 | read | the accumulated count, offset binary: the computation subtracts `0x7FFF` |
//! | `0x0F` | 16 | read | the counts in one 50 ms unit, which the computation divides by; outside `0x449..0xA6F` it answers an error (32765) |
//! | `0x15` | 16 | read | one unit's count, half of `0x0F` with no current; zero answers an error (32766) |
//! | `0x16` | 16 | read, write | the byte lane of the next write to `0x17` (1 the low byte, 2 the high), written by the accessor |
//! | `0x17` | 16 | read, write | its high byte written, then read back |
//!
//! The current, as the driver computes it (`0xBF404`) \[C:fw\]: over a period of `n` units (`0x0D` + 1) it is 1100 mA ×
//! (`0x0E` − `0x7FFF`) / (`n` × `0x0F`), less 1100/1024 mA (the gauge's own offset \[D\]); from one unit it is 2200 mA
//! × (`0x15` / `0x0F` − 1/2), less the same. It is positive out of the battery \[C:fw: the phone's consumption is the
//! gauge's current plus the charger's mean (`0xC0798`)\].
//!
//! The model is a register file of the table's ten rows at their widths. A write to a writable register stores the
//! value (masked to its width; the driver's accessor writes the whole register it has merged); a write to a read-only
//! register is dropped and counted; a register the table has no row for reads 0 and drops writes, counted. The three
//! counters answer the battery's current, which the node gives with each read, as the counts the driver turns back into
//! it. No current is integrated: a read answers the current of its own moment for the whole period \[S\]. `0x0F` is
//! [`TICKS_PER_UNIT`], the sleep clock's ticks in one 50 ms unit, which the driver's window admits. Register `0x00`
//! reads 0 \[U\]: nothing reads it.
//!
//! State: the register file and the counts (the `zocus` section); the device number is compared on load.

use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

/// The model's key, as a board's part names it (`ngfxe_desc::CurrentGaugePart::model`; the node checks it).
pub const MODEL_KEY: &str = "zocus";

/// The `zocus` section's version.
pub const STATE_VERSION: u32 = 1;
/// The gauge's section leaf (`tiku.zocus` on the node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("zocus", STATE_VERSION);

/// The driver's table's rows: registers `0x00` to `0x17`.
pub const REGS: usize = 24;

/// The registers the driver names.
pub mod reg {
    /// Bit 6: written 1 at a measurement's set-up and read back.
    pub const SETUP: u8 = 0x01;
    /// Bit 6: 1 starts a measurement.
    pub const START: u8 = 0x02;
    /// Bit 2: the counter's enable.
    pub const ENABLE: u8 = 0x05;
    /// The integration period, in 50 ms units less one (8 bits).
    pub const PERIOD: u8 = 0x0D;
    /// The accumulated count, offset binary around [`super::ZERO_POINT`].
    pub const COUNT: u8 = 0x0E;
    /// A count the computation divides by.
    pub const REFERENCE: u8 = 0x0F;
    /// A count the computation divides by; zero is an error.
    pub const SAMPLES: u8 = 0x15;
    /// The byte lane of the next write to [`TRIM`].
    pub const LANE: u8 = 0x16;
    /// Its high byte written and read back.
    pub const TRIM: u8 = 0x17;
}

/// A row of the driver's table: the register's width in bits and whether the driver may write it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Row {
    /// Its width in bits.
    pub width: u8,
    /// The driver may write it.
    pub writable: bool,
}

const fn rw(width: u8) -> Option<Row> {
    Some(Row { width, writable: true })
}

const fn ro(width: u8) -> Option<Row> {
    Some(Row { width, writable: false })
}

/// The driver's table, register by register; `None` where it has no register.
pub const ROWS: [Option<Row>; REGS] = [
    ro(16),
    rw(16),
    rw(16),
    None,
    None,
    rw(16),
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    rw(8),
    ro(16),
    ro(16),
    None,
    None,
    None,
    None,
    None,
    ro(16),
    rw(16),
    rw(16),
];

/// The zero point the computation subtracts from [`reg::COUNT`] \[C:fw\].
pub const ZERO_POINT: u16 = 0x7FFF;
/// What [`reg::REFERENCE`] reads: the sleep clock's ticks in one 50 ms unit, 32,768 × 0.05 \[S: a count inside the
/// driver's window, `0x449..0xA6F`\].
pub const TICKS_PER_UNIT: u16 = 1638;
/// The current at a count of every tick, mA \[C:fw\].
const FULL_MA: i64 = 1100;
/// The offset the driver takes off, as the fraction of [`FULL_MA`] it is \[C:fw\].
const OFFSET_DIV: i64 = 1024;

/// The ticks `units` units count at `ma` mA out of the battery (negative: into it): the driver's computation inverted,
/// rounded to the nearest.
const fn ticks(ma: i32, units: i64) -> i64 {
    let n = units * TICKS_PER_UNIT as i64;
    let d = FULL_MA * OFFSET_DIV;
    let x = (ma as i64 * OFFSET_DIV + FULL_MA) * n;
    (2 * x + if x < 0 { -d } else { d }) / (2 * d)
}

/// The gauge.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub struct Zocus {
    /// The CBUS device it answers at.
    #[fact("the board's: the CBUS device number")]
    device: u8,
    /// The register file: the writable registers' values.
    #[state]
    reg: [u16; REGS],
    /// Reads answered.
    #[state]
    reads: u64,
    /// Writes taken.
    #[state]
    writes: u64,
    /// Writes to a read-only register, dropped.
    #[state]
    refused: u64,
    /// Accesses to a register the driver's table has no row for.
    #[state]
    unknown: u64,
}

impl Zocus {
    /// Its known-limitations row (`ngfxe-part-power::zocus`): the current is not integrated over the period.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "zocus",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The gauge at CBUS device `device`, its registers cleared.
    #[must_use]
    pub const fn new(device: u8) -> Zocus {
        Zocus {
            device,
            reg: [0; REGS],
            reads: 0,
            writes: 0,
            refused: 0,
            unknown: 0,
        }
    }

    /// The CBUS device it answers at.
    #[must_use]
    pub const fn device(&self) -> u8 {
        self.device
    }

    /// The driver's row for register `r`.
    #[must_use]
    pub const fn row(r: u8) -> Option<Row> {
        if (r as usize) < REGS { ROWS[r as usize] } else { None }
    }

    /// Reads answered.
    #[must_use]
    pub const fn reads(&self) -> u64 {
        self.reads
    }

    /// Writes taken.
    #[must_use]
    pub const fn writes(&self) -> u64 {
        self.writes
    }

    /// Writes to a read-only register, dropped.
    #[must_use]
    pub const fn refused(&self) -> u64 {
        self.refused
    }

    /// Accesses to a register the driver's table has no row for.
    #[must_use]
    pub const fn unknown(&self) -> u64 {
        self.unknown
    }

    /// A CBUS read of register `r` while `ma` mA flow out of the battery (negative: into it).
    pub fn read(&mut self, r: u8, ma: i32) -> u16 {
        let Some(row) = Zocus::row(r) else {
            self.unknown = self.unknown.wrapping_add(1);
            return 0;
        };
        self.reads = self.reads.wrapping_add(1);
        match r {
            // the driver refuses a count of 0 and one within a unit of the top (0xBF47C)
            reg::COUNT => {
                let units = i64::from(self.reg[usize::from(reg::PERIOD)]) + 1;
                let top = i64::from(u16::MAX - TICKS_PER_UNIT);
                (i64::from(ZERO_POINT) + ticks(ma, units)).clamp(1, top) as u16
            }
            reg::REFERENCE => TICKS_PER_UNIT,
            reg::SAMPLES => {
                let half = i64::from(TICKS_PER_UNIT / 2);
                (half + ticks(ma, 1) / 2).clamp(1, i64::from(TICKS_PER_UNIT)) as u16
            }
            _ if row.writable => self.reg[usize::from(r)],
            // register 0: nothing reads it [U]
            _ => 0,
        }
    }

    /// A CBUS write of `value` to register `r`.
    pub fn write(&mut self, r: u8, value: u16) {
        match Zocus::row(r) {
            None => self.unknown = self.unknown.wrapping_add(1),
            Some(row) if !row.writable => self.refused = self.refused.wrapping_add(1),
            Some(row) => {
                let mask = if row.width >= 16 {
                    0xFFFF
                } else {
                    (1u16 << row.width) - 1
                };
                self.reg[usize::from(r)] = value & mask;
                self.writes = self.writes.wrapping_add(1);
            }
        }
    }

    /// A reset of the power chip's supply (PURX): the registers cleared; the counts kept, as a run's record.
    pub const fn reset(&mut self) {
        self.reg = [0; REGS];
    }

    /// The gauge's report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "zocus: device {} reads={} writes={} refused={} unknown={} enable={} period={}",
            self.device,
            self.reads,
            self.writes,
            self.refused,
            self.unknown,
            (self.reg[usize::from(reg::ENABLE)] >> 2) & 1,
            self.reg[usize::from(reg::PERIOD)]
        )
    }
}
