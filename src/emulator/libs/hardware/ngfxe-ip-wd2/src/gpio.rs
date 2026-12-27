// SPDX-License-Identifier: MPL-2.0

//! GPIO, the PDA generation's general-purpose pins: two banks of 32 lines, at `0x0C3C7000` and `0x0C3C7020` (`0x1C`
//! bytes each) on TIKU's die \[C:fw\], one [`Gpio`] a bank.
//!
//! The seven 32-bit registers are named \[C:fw: Nokia's register database, both TIKU devices\]; bit *n* is the bank's
//! line *n*. There is no interrupt register, so a bank raises nothing.
//!
//! The firmware's early initialisation \[C:fw: the 6230's 05.50\] writes each bank's `DATASET`, `PWRDNCTRL` and
//! `DATADIR`: bank 0's `DATADIR ← 0x3E2FBFFF`, bank 1's `← 0x1FF80014`, bank 0's `PWRDNCTRL ← 0xFFDFFFFF`. One driver
//! read-modify-writes bank 0's `DATADIR`. The lines are read through the image's per-pin table.
//!
//! The model:
//!
//! - In `DATADIR`, a 1 makes the line an input, the opposite of the UPP's GenIO \[S: the boot's bank-0 word sets bits 0
//!   to 13 and clears 22 and 24, where the board's FM tuner is written to (its write enable and its clock); the service
//!   manual's GPIO6, GPIO7 and GPIO13, the direct keys, are the keyboard interface's pads, not this bank's lines\].
//! - `DATAIN` reads an output line's latch and an input line's level as the board drives it ([`Gpio::drive`]). An
//!   input nobody drives reads 0 \[S: the pulls are not read\].
//! - `PWRDNCTRL` and `ID` are latches \[U\].
//!
//! The port (`docs/architecture/machine.md#ports`), which the pin kit implements: inside the access, a changed output
//! latch tells [`GpioPorts::on_line`], line by line in ascending order. After every register write the board may drive
//! levels back ([`GpioPorts::after_write`]). [`Gpio::driven`] says how the chip drives a line.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};

/// Bank 0's base \[C:fw\].
pub const BASE: u32 = 0x0C3C_7000;
/// The banks' spacing: bank `n` at `BASE + n × STRIDE` \[C:fw\].
pub const STRIDE: u32 = 0x20;
/// The banks \[C:fw\].
pub const BANKS: usize = 2;
/// Lines a bank \[C:fw\].
pub const LINES: u32 = 32;
/// A bank's window in bytes: seven registers \[C:fw\].
pub const SPAN: u32 = 0x1C;

/// `ID` \[U: never reached\].
pub const ID: u32 = 0x00;
/// `DATAIN`, read-only: the lines' levels.
pub const DATAIN: u32 = 0x04;
/// `DATAOUT`: the output latch.
pub const DATAOUT: u32 = 0x08;
/// `DATASET`, write-only: a one sets the latch's bit.
pub const DATASET: u32 = 0x0C;
/// `DATACLEAR`, write-only: a one clears the latch's bit.
pub const DATACLEAR: u32 = 0x10;
/// `DATADIR`: a one makes the line an input.
pub const DATADIR: u32 = 0x14;
/// `PWRDNCTRL` \[U\].
pub const PWRDNCTRL: u32 = 0x18;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The block's section leaf (`tiku.gpio.1` on the node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("gpio", STATE_VERSION);

/// Bank `n`'s base.
#[must_use]
pub const fn base(n: usize) -> u32 {
    BASE + (n as u32) * STRIDE
}

/// The board around a bank's lines. Every method runs inside the register access that caused it.
pub trait GpioPorts {
    /// Line `line` (the bank's first line plus the bit) had its output latch changed to `level`.
    fn on_line(&mut self, line: u32, level: bool, fx: &mut Effects);
    /// After every register write, the latch's observers done: the board may drive levels back ([`Gpio::drive`]).
    fn after_write(&mut self, gpio: &mut Gpio, fx: &mut Effects) {
        let _ = (gpio, fx);
    }
}

/// No board: no observer.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NoBoard;

impl GpioPorts for NoBoard {
    fn on_line(&mut self, _: u32, _: bool, _: &mut Effects) {}
}

/// One bank.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
pub struct Gpio {
    /// The bank's first line: 0 or 32.
    #[fact("the bank's first line")]
    pub first: u32,
    /// `ID`'s latch.
    #[state]
    pub id: u32,
    /// The output latch.
    #[state]
    pub out: u32,
    /// `DATADIR`: a one an input.
    #[state]
    pub dir: u32,
    /// `PWRDNCTRL`'s latch.
    #[state]
    pub pwrdn: u32,
    /// Levels the board drives ...
    #[state]
    pub input: u32,
    /// ... on these lines.
    #[state]
    pub in_mask: u32,
    /// Writes per register, indexed `off >> 2`, the model's count; a reset keeps them.
    #[state]
    pub n_wr: [u64; 7],
    /// Latch changes per line.
    #[state]
    pub n_edges: [u64; LINES as usize],
    /// The latch's new value a write owes the ports.
    #[skip(transient)]
    owed: Option<u32>,
}

impl Gpio {
    /// Bank `n` (0 or 1): every line an input, nothing driven, every latch 0 \[S\].
    #[must_use]
    pub const fn new(n: usize) -> Gpio {
        Gpio {
            first: (n as u32) * LINES,
            id: 0,
            out: 0,
            dir: u32::MAX,
            pwrdn: 0,
            input: 0,
            in_mask: 0,
            n_wr: [0; 7],
            n_edges: [0; LINES as usize],
            owed: None,
        }
    }

    /// `DATAIN`: each output line's latch, each input line's driven level (0 undriven).
    #[must_use]
    const fn datain(&self) -> u32 {
        (self.out & !self.dir) | (self.input & self.in_mask & self.dir)
    }

    /// The bit of `line` in this bank, if it is this bank's.
    const fn bit(&self, line: u32) -> Option<u32> {
        if line >= self.first && line < self.first + LINES {
            Some(line - self.first)
        } else {
            None
        }
    }

    /// Drive `line` from outside the chip at `level`; `None` releases it (it reads 0 as an input). A line of another
    /// bank is ignored.
    pub const fn drive(&mut self, line: u32, level: Option<bool>) {
        let Some(b) = self.bit(line) else { return };
        let m = 1u32 << b;
        match level {
            Some(l) => {
                self.in_mask |= m;
                if l {
                    self.input |= m;
                } else {
                    self.input &= !m;
                }
            }
            None => {
                self.in_mask &= !m;
                self.input &= !m;
            }
        }
    }

    /// The level `DATAIN` reads on `line`; `false` for another bank's.
    #[must_use]
    pub const fn level(&self, line: u32) -> bool {
        match self.bit(line) {
            Some(b) => (self.datain() >> b) & 1 != 0,
            None => false,
        }
    }

    /// How the chip drives `line`: `Some(latch)` while it is an output, `None` while an input or another bank's.
    #[must_use]
    pub const fn driven(&self, line: u32) -> Option<bool> {
        match self.bit(line) {
            Some(b) if (self.dir >> b) & 1 == 0 => Some((self.out >> b) & 1 != 0),
            _ => None,
        }
    }

    /// The register at `off` (word-aligned) as a debugger reads it.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        match off & !3 {
            ID => self.id,
            DATAIN => self.datain(),
            DATAOUT => self.out,
            DATADIR => self.dir,
            PWRDNCTRL => self.pwrdn,
            _ => 0,
        }
    }

    fn count_wr(&mut self, off: u32) {
        if let Some(n) = self.n_wr.get_mut((off >> 2) as usize) {
            *n = n.wrapping_add(1);
        }
    }

    fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(self.value(a.off), a)
    }

    fn wr_id(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.count_wr(ID);
        self.id = lanes::merge(self.id, a, v);
    }

    fn wr_out(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.count_wr(DATAOUT);
        self.owed = Some(lanes::merge(self.out, a, v));
    }

    fn wr_set(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.count_wr(DATASET);
        self.owed = Some(self.out | lanes::merge(0, a, v));
    }

    fn wr_clear(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.count_wr(DATACLEAR);
        self.owed = Some(self.out & !lanes::merge(0, a, v));
    }

    fn wr_dir(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.count_wr(DATADIR);
        self.dir = lanes::merge(self.dir, a, v);
    }

    fn wr_pwrdn(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.count_wr(PWRDNCTRL);
        self.pwrdn = lanes::merge(self.pwrdn, a, v);
    }

    /// The latch to `newv`, its observers told line by line in ascending order.
    fn set_out<P: GpioPorts + ?Sized>(&mut self, newv: u32, ports: &mut P, fx: &mut Effects) {
        let old = self.out;
        self.out = newv;
        let mut changed = old ^ newv;
        let mut b = 0u32;
        while changed != 0 {
            if changed & 1 != 0 {
                if let Some(n) = self.n_edges.get_mut(b as usize) {
                    *n = n.wrapping_add(1);
                }
                ports.on_line(self.first + b, (newv >> b) & 1 != 0, fx);
            }
            b += 1;
            changed >>= 1;
        }
    }

    /// A read with the board wired (the board reads nothing back here: the levels it drives are [`Gpio::drive`]'s).
    pub fn read_with<P: GpioPorts + ?Sized>(&mut self, a: &Access, fx: &mut Effects, _: &mut P) -> u32 {
        REGS.read(self, a, fx)
    }

    /// A write with the board wired: a latch change runs its observers line by line as the write's last step, inside
    /// the access, then the board's [`GpioPorts::after_write`].
    pub fn write_with<P: GpioPorts + ?Sized>(&mut self, a: &Access, value: u32, fx: &mut Effects, ports: &mut P) {
        self.owed = None;
        REGS.write(self, a, value, fx);
        if let Some(newv) = self.owed.take() {
            self.set_out(newv, ports, fx);
        }
        ports.after_write(self, fx);
    }
}

regs! {
    /// A bank's registers at their offsets in Nokia's register database.
    pub const REGS: RegTable<Gpio> = "PDA GPIO" {
        0x00 ID        L0 off rw(Gpio::rd, Gpio::wr_id);
        0x04 DATAIN    L1 off r(Gpio::rd);
        0x08 DATAOUT   L1 off rw(Gpio::rd, Gpio::wr_out);
        0x0C DATASET   L1 off w(Gpio::wr_set);
        0x10 DATACLEAR L1 off w(Gpio::wr_clear);
        0x14 DATADIR   L1 off rw(Gpio::rd, Gpio::wr_dir);
        0x18 PWRDNCTRL L0 off rw(Gpio::rd, Gpio::wr_pwrdn);
    }
}

impl Device for Gpio {
    const FIDELITY: Fidelity = Fidelity {
        device: "pda.gpio",
        rung: Rung::L1,
        target: Rung::L1,
    };

    /// The bank alone ([`Gpio::read_with`] with no board).
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.read_with(a, fx, &mut NoBoard)
    }

    /// The bank alone ([`Gpio::write_with`] with no board).
    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.write_with(a, value, fx, &mut NoBoard);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Some(lanes::peek(self.value(off), off, w))
    }

    /// Every line an input, the latches 0 \[S\]; what the board drives and the counters survive.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.id = 0;
        self.out = 0;
        self.dir = u32::MAX;
        self.pwrdn = 0;
    }
}
