// SPDX-License-Identifier: MPL-2.0

//! FUNCIF ("Toplevel"), TIKU's pad functions at `0x0C306000` (`0x28` bytes): the function each pad carries
//! (`FIFPSR1`–`FIFPSR12`), the pulls and three interrupt words \[C:fw\].
//!
//! The register names are Nokia's register tool's, device "TikuEdge v1.1" \[C:fw\]: twenty read-write 16-bit words
//! ([`REGS`]). The last, `FIFRAMSLP` at `+0x28`, lies one word past the image's window ([`SIZE`]); the model answers it
//! ([`SPAN`]). `+0x14` holds none (the tool's "Tiku v1.1" device has a spare there).
//!
//! The software \[C:fw: the 6230's 05.50\] only read-modify-writes: `FIFPSR2`–`5`, `7` and `8`, `FIFRFIFR` and
//! `FIFPUPD` at their own sites, and `FIFCTLR` and the function fields through the image's per-pin tables
//! ([`PIN_CONTROL`], [`PIN_FUNCTION`]). The exception is the pad table, the early initialisation's 24 (address, value)
//! stores: thirteen land here (`FIFPSR3`, `FIFPUPD`, then `FIFPSR1`–`8` and `FIFPSR10`–`12`), the rest in the 2G body's
//! PUP and UIF. Nothing reaches the interrupt words, `FIFBURNIN`, `FIFPSR9` or `FIFRAMSLP`.
//!
//! The TX loop self-tests (`ST_TX_IDP_LOOP_TEST` on pins 2 and 3, `ST_TX_IQ_DP_LOOP_TEST` on 4 and 5) switch their two
//! pads to general pins through the tables and back. Eight stores clear `FIFRFIFR`'s bits 5 and 4, set each pad's
//! control bit and clear each pad's function field (a clear, then a store of the new value, 0). After the loop, seven
//! stores restore each field and bit and write `FIFRFIFR` back.
//!
//! The model is a latch per register with its reads and writes counted, and the writes that changed it (a pad switched)
//! counted apart ([`Funcif::switched`]). A node that routes a pad reads a pin's control bit and function field through
//! the tables ([`Funcif::control`], [`Funcif::function`]). What a function connects a pad to, the pulls' levels and the
//! interrupt words' sources are \[U\]; the words store. Reset values are 0 \[S\]: the pad table writes every function
//! register the firmware reads before it reads one.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;

/// The block's base on TIKU's die \[C:fw\].
pub const BASE: u32 = 0x0C30_6000;
/// Its window: the image's register-block table's extent \[C:fw\].
pub const SIZE: u32 = 0x28;
/// The words the model answers: to `FIFRAMSLP`, the register tool's last, one word past the window \[C:fw\].
pub const SPAN: u32 = 0x2A;
/// Halfword slots.
pub const NREGS: usize = (SPAN / 2) as usize;

/// `FIFPSR1`'s offset: pins 0–7's function fields.
pub const FIFPSR1: u32 = 0x00;
/// `FIFPSR2`'s offset.
pub const FIFPSR2: u32 = 0x02;
/// `FIFPSR3`'s offset.
pub const FIFPSR3: u32 = 0x04;
/// `FIFPSR7`'s offset.
pub const FIFPSR7: u32 = 0x0C;
/// `FIFPSR8`'s offset, with the USB block's sense of a cable ([`Funcif::usb_attached`]).
pub const FIFPSR8: u32 = 0x0E;
/// `FIFPSR8`: the USB block is told of a cable by [`USB_TOLD`], not by the cable's voltage \[C:fw: 05.50 sets it at the USB
/// driver's start\].
pub const USB_BY_SOFTWARE: u16 = 1 << 9;
/// `FIFPSR8`: a cable is there, as the software tells the USB block \[C:fw: set 10 ms after the cable's interrupt, cleared
/// 10 ms after the one of its going\].
pub const USB_TOLD: u16 = 1 << 10;
/// `FIFRFIFR`'s offset: the TX loop tests clear its bits 5 and 4.
pub const FIFRFIFR: u32 = 0x10;
/// `FIFCTLR`'s offset: each pin's control bit.
pub const FIFCTLR: u32 = 0x12;
/// `FIFINT0`'s offset, the first of the three interrupt words.
pub const FIFINT0: u32 = 0x16;
/// `FIFPUPD`'s offset: the pulls.
pub const FIFPUPD: u32 = 0x1C;
/// `FIFBURNIN`'s offset.
pub const FIFBURNIN: u32 = 0x1E;
/// `FIFPSR9`'s offset.
pub const FIFPSR9: u32 = 0x20;
/// `FIFRAMSLP`'s offset.
pub const FIFRAMSLP: u32 = 0x28;

/// `FIFPSRn`'s offset, `n` in `1..=12`: eight words from `+0x00`, four from `+0x20`.
#[must_use]
pub const fn fifpsr(n: u32) -> u32 {
    if n <= 8 { (n - 1) * 2 } else { FIFPSR9 + (n - 9) * 2 }
}

/// A pin's field: the register that holds it and its mask there.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Field {
    /// The register's offset.
    pub reg: u32,
    /// The field's bits.
    pub mask: u16,
}

const fn ctl(mask: u16) -> Option<Field> {
    Some(Field { reg: FIFCTLR, mask })
}

const fn fun(reg: u32, mask: u16) -> Option<Field> {
    Some(Field { reg, mask })
}

/// Each pin's control bit, by the firmware's pin number (pins 10 and 11 have none) \[C:fw: 05.50's per-pin table at
/// `0x74309C`, fifteen rows; the helper that sets or clears a pin's bit reads it\]. A pin's bit is set while the TX
/// loop tests drive the pin as a general one \[C:fw\]; what the bit selects is not read \[U\].
pub const PIN_CONTROL: [Option<Field>; 15] = [
    ctl(0x0001),
    ctl(0x0002),
    ctl(0x0004),
    ctl(0x0008),
    ctl(0x0010),
    ctl(0x0020),
    ctl(0x0040),
    ctl(0x0080),
    ctl(0x0100),
    ctl(0x0200),
    None,
    None,
    ctl(0x0400),
    ctl(0x0800),
    ctl(0x1000),
];

/// Each pin's function field, by the firmware's pin number (pins 10, 11 and 15–17 have none) \[C:fw: 05.50's per-pin
/// table at `0x743114`, 21 rows; the helper that sets a pin's function reads it\]: pins 0–7 two bits each of `FIFPSR1`,
/// 8–9 of `FIFPSR2`, 12–14 and 19–20 of `FIFPSR3`, 18 one bit of `FIFPSR7`. Function 0 is the general pin's \[D: the TX
/// loop tests store 0 there before driving the pin through GPIO\].
pub const PIN_FUNCTION: [Option<Field>; 21] = [
    fun(FIFPSR1, 0x0003),
    fun(FIFPSR1, 0x000C),
    fun(FIFPSR1, 0x0030),
    fun(FIFPSR1, 0x00C0),
    fun(FIFPSR1, 0x0300),
    fun(FIFPSR1, 0x0C00),
    fun(FIFPSR1, 0x3000),
    fun(FIFPSR1, 0xC000),
    fun(FIFPSR2, 0x0003),
    fun(FIFPSR2, 0x000C),
    None,
    None,
    fun(FIFPSR3, 0x0003),
    fun(FIFPSR3, 0x000C),
    fun(FIFPSR3, 0x0030),
    None,
    None,
    None,
    fun(FIFPSR7, 0x0800),
    fun(FIFPSR3, 0x0300),
    fun(FIFPSR3, 0x0C00),
];

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`tiku.funcif` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("funcif", STATE_VERSION);

/// FUNCIF. Its fields are its section's, in order.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Funcif {
    /// The latches, by offset / 2 (`+0x14`'s unused).
    #[state]
    pub reg: [u16; NREGS],
    /// Reads per latch.
    #[state]
    pub n_rd: [u64; NREGS],
    /// Writes per latch.
    #[state]
    pub n_wr: [u64; NREGS],
    /// Writes per latch that changed it: the pads switched.
    #[state]
    pub n_switched: [u64; NREGS],
}

impl Default for Funcif {
    fn default() -> Self {
        Funcif::new()
    }
}

impl Funcif {
    /// The block at its reset.
    #[must_use]
    pub const fn new() -> Funcif {
        Funcif {
            reg: [0; NREGS],
            n_rd: [0; NREGS],
            n_wr: [0; NREGS],
            n_switched: [0; NREGS],
        }
    }

    /// The latch at `off`; 0 past the registers.
    #[must_use]
    pub const fn latch(&self, off: u32) -> u16 {
        if off < SPAN { self.reg[(off / 2) as usize] } else { 0 }
    }

    /// The writes that changed the latch at `off`; 0 past the registers.
    #[must_use]
    pub const fn switched(&self, off: u32) -> u64 {
        if off < SPAN {
            self.n_switched[(off / 2) as usize]
        } else {
            0
        }
    }

    /// Pin `pin`'s control bit ([`PIN_CONTROL`]); `None` for a pin without one.
    #[must_use]
    pub fn control(&self, pin: usize) -> Option<bool> {
        let f = PIN_CONTROL.get(pin).copied().flatten()?;
        Some(self.latch(f.reg) & f.mask != 0)
    }

    /// Pin `pin`'s function ([`PIN_FUNCTION`]): its field's value, shifted down; `None` for a pin without one.
    #[must_use]
    pub fn function(&self, pin: usize) -> Option<u16> {
        let f = PIN_FUNCTION.get(pin).copied().flatten()?;
        Some((self.latch(f.reg) & f.mask) >> f.mask.trailing_zeros())
    }

    /// Whether the USB block sees a cable, with the voltage of one where `voltage`.
    #[must_use]
    pub const fn usb_attached(&self, voltage: bool) -> bool {
        let v = self.latch(FIFPSR8);
        if v & USB_BY_SOFTWARE != 0 {
            v & USB_TOLD != 0
        } else {
            voltage
        }
    }

    /// The reset: every latch 0 \[S\], the counts kept.
    pub fn reset_state(&mut self) {
        self.reg = [0; NREGS];
    }

    fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        let i = (a.off / 2) as usize;
        self.n_rd[i] += 1;
        u32::from(self.reg[i])
    }

    fn wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let i = (a.off / 2) as usize;
        self.n_wr[i] += 1;
        let v = v as u16;
        if self.reg[i] != v {
            self.n_switched[i] += 1;
        }
        self.reg[i] = v;
    }

    /// One report line: the function registers and the pins' control word, the switches.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        write!(f, "funcif    ")?;
        for n in 1..=12 {
            write!(f, " PSR{n}=0x{:04X}", self.latch(fifpsr(n)))?;
        }
        writeln!(
            f,
            "  RFIFR=0x{:04X} CTLR=0x{:04X} PUPD=0x{:04X}; writes {}, switches {}",
            self.latch(FIFRFIFR),
            self.latch(FIFCTLR),
            self.latch(FIFPUPD),
            self.n_wr.iter().sum::<u64>(),
            self.n_switched.iter().sum::<u64>()
        )
    }
}

regs! {
    /// FUNCIF's table in the register tool's names, each a latch; the words nothing reaches at L0.
    pub const REGS: RegTable<Funcif> = "FUNCIF" {
        0x00 FIFPSR1   L1 off rw(Funcif::rd, Funcif::wr);
        0x02 FIFPSR2   L1 off rw(Funcif::rd, Funcif::wr);
        0x04 FIFPSR3   L1 off rw(Funcif::rd, Funcif::wr);
        0x06 FIFPSR4   L1 off rw(Funcif::rd, Funcif::wr);
        0x08 FIFPSR5   L1 off rw(Funcif::rd, Funcif::wr);
        0x0A FIFPSR6   L1 off rw(Funcif::rd, Funcif::wr);
        0x0C FIFPSR7   L1 off rw(Funcif::rd, Funcif::wr);
        0x0E FIFPSR8   L1 off rw(Funcif::rd, Funcif::wr);
        0x10 FIFRFIFR  L1 off rw(Funcif::rd, Funcif::wr);
        0x12 FIFCTLR   L1 off rw(Funcif::rd, Funcif::wr);
        0x16 FIFINT0   L0 off rw(Funcif::rd, Funcif::wr);
        0x18 FIFINT1   L0 off rw(Funcif::rd, Funcif::wr);
        0x1A FIFINT2   L0 off rw(Funcif::rd, Funcif::wr);
        0x1C FIFPUPD   L1 off rw(Funcif::rd, Funcif::wr);
        0x1E FIFBURNIN L0 off rw(Funcif::rd, Funcif::wr);
        0x20 FIFPSR9   L1 off rw(Funcif::rd, Funcif::wr);
        0x22 FIFPSR10  L1 off rw(Funcif::rd, Funcif::wr);
        0x24 FIFPSR11  L1 off rw(Funcif::rd, Funcif::wr);
        0x26 FIFPSR12  L1 off rw(Funcif::rd, Funcif::wr);
        0x28 FIFRAMSLP L0 off rw(Funcif::rd, Funcif::wr);
    }
}

impl Device for Funcif {
    const FIDELITY: Fidelity = Fidelity {
        device: "funcif",
        rung: Rung::L1,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    /// Side-effect free: a latch; 0 past the registers.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(u32::from(self.latch(off)))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}
