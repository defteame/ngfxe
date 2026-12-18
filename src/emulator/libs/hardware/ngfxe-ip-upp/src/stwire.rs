// SPDX-License-Identifier: MPL-2.0

//! The self-test wiring: the TESTIF connection-test lines, the board nets and companion (UEM) loops they reach, and
//! MBUS pin-direct mode.
//!
//! With this wiring all 13 power-up loop tests pass. TESTIF is a pin-boundary block: while a line's bit is set in
//! `TIFCTLPC`/`TIFCTHPC`, one UPP↔UEM interface pin is driven from, or read through, a GenIO data bit, and the loop
//! closes inside the UEM. Firmware side \[C\]; pin identities \[D\]; TX I-vs-Q \[S\].
//!
//! The wiring is a hook on the PUP block, its STATUS/MBUS-SR read filter ([`StWire::read_filter`];
//! `docs/architecture/machine.md#ports`). It reads the PUP's output latch and register file and the UEM's write-port
//! registers through one port per peer: [`PupPort`] and [`UemPort`] (the companion's register file, or `()` for none).
//! A part on the GenIO pads (the FM tuner) is the board's; its node fits it on the PUP's pin observer.
//!
//! State: the TESTIF latches ([`TestIf`]) and three counters, the `upp.stwire` section. The wiring itself
//! ([`PinWiring`]) is board data, not state.

use alloc::borrow::Cow;
use core::fmt;

use ngfxe_emu_state::Visit;

use crate::pup::{BANK_PINS, MBUS_CR2, MBUS_SR, PSTR1, PSTR2, PSTR3};
use crate::testif::{TIFCTHPC, TIFCTLPC, TestIf};

/// A TESTIF connection-test line (UPP silicon): its `TIFCTLPC` bit (0..11) or `12 + TIFCTHPC` bit, the GenIO data bit
/// carrying it, its direction and the UPP pin's function name.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PwLine {
    /// The line.
    pub line: u8,
    /// The GenIO bit (0..47).
    pub genio: u8,
    /// Board → UPP (sensed) rather than UPP → board.
    pub upp_in: bool,
    /// The UPP pin's function name.
    pub pin: &'static str,
}

/// A board net: which companion pin a UPP pin reaches.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PwNet {
    /// The UPP pin.
    pub upp_pin: &'static str,
    /// The companion's pin.
    pub peer_pin: &'static str,
}

/// One enable of a companion loop: `(reg[reg & 31] & mask) == eq` on the UEM's write-port register file, or with a
/// `device` on the file of the companion's second CBUS device (a UEMEK's).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PwCond {
    /// The register.
    pub reg: u8,
    /// The bits compared.
    pub mask: u16,
    /// Their required value.
    pub eq: u16,
    /// The CBUS device of the register when it is not the companion's own: `None` for the UEM's file.
    pub device: Option<u8>,
}

/// A companion-internal loop path.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PwLoop {
    /// The companion pin the loop follows.
    pub from: &'static str,
    /// The companion pin it drives.
    pub to: &'static str,
    /// A companion pin that gates it; `None` (or empty): ungated.
    pub gate: Option<&'static str>,
    /// The gate's required level.
    pub gate_level: u8,
    /// `to`'s level while the loop is off.
    pub idle: u8,
    /// The enables (at most three).
    pub cond: Cow<'static, [PwCond]>,
}

/// A board's self-test wiring, plain data: its tables borrowed from a literal, or owned, made by the node from the
/// board's descriptors.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PinWiring {
    /// The TESTIF lines.
    pub line: Cow<'static, [PwLine]>,
    /// The board nets.
    pub net: Cow<'static, [PwNet]>,
    /// The companion loops.
    pub loops: Cow<'static, [PwLoop]>,
    /// The UPP pin of the MBUS pad's TX; `None`: no MBUS loop.
    pub mbus_tx: Option<&'static str>,
    /// The UPP pin of the MBUS pad's RX.
    pub mbus_rx: Option<&'static str>,
    /// UEMStatusR bits the board forces set (the backup cell).
    pub uem_status_set: u16,
    /// UEMStatusR bits the board forces clear.
    pub uem_status_clear: u16,
    /// The level an undriven input pad reads.
    pub genio_float_level: u8,
}

// --- the ports -------------------------------------------------------------------------------------------------------
//
// One trait per peer. The read filter takes the PUP and the UEM as generic parameters (the PUP hands its filter a
// shared view of itself); the node adapts the concrete models.

/// What the wiring reads of the PUP: its output latch and its register file.
pub trait PupPort {
    /// GenIO `pin`'s output latch (false past pin 47).
    fn out(&self, pin: u32) -> bool;
    /// The register latch at byte offset `off` (halfword slot `off >> 1`).
    fn reg(&self, off: u32) -> u16;
}

/// The companion as the wiring reaches it: the write-port register file a loop's enables read. The register file itself
/// is one (`&uem.reg`), and so is an `Option` of one.
pub trait UemPort {
    /// Write-port register `reg` (0..31). The default reads 0, as with no companion.
    fn reg(&self, reg: u32) -> u16 {
        let _ = reg;
        0
    }

    /// Register `reg` (0..31) of the companion's CBUS device `device` other than its own (a UEMEK's device 2). The
    /// default reads 0, as for a companion of one device.
    fn reg_at(&self, device: u8, reg: u32) -> u16 {
        let _ = (device, reg);
        0
    }
}

/// No companion: every enable reads 0.
impl UemPort for () {}

/// The register file itself: `reg` indexes it (0 past its end).
impl UemPort for [u16] {
    fn reg(&self, reg: u32) -> u16 {
        self.get(reg as usize).copied().unwrap_or(0)
    }
}

/// The register file itself, as an array.
impl<const N: usize> UemPort for [u16; N] {
    fn reg(&self, reg: u32) -> u16 {
        self.get(reg as usize).copied().unwrap_or(0)
    }
}

/// A companion that may be absent (`None`: every enable reads 0).
impl<T: UemPort> UemPort for Option<T> {
    fn reg(&self, reg: u32) -> u16 {
        self.as_ref().map_or(0, |u| u.reg(reg))
    }
    fn reg_at(&self, device: u8, reg: u32) -> u16 {
        self.as_ref().map_or(0, |u| u.reg_at(device, reg))
    }
}

impl<T: UemPort + ?Sized> UemPort for &T {
    fn reg(&self, reg: u32) -> u16 {
        (**self).reg(reg)
    }
    fn reg_at(&self, device: u8, reg: u32) -> u16 {
        (**self).reg_at(device, reg)
    }
}

impl<T: PupPort + ?Sized> PupPort for &T {
    fn out(&self, pin: u32) -> bool {
        (**self).out(pin)
    }
    fn reg(&self, off: u32) -> u16 {
        (**self).reg(off)
    }
}

impl<T: PupPort + ?Sized> PupPort for &mut T {
    fn out(&self, pin: u32) -> bool {
        (**self).out(pin)
    }
    fn reg(&self, off: u32) -> u16 {
        (**self).reg(off)
    }
}

/// The self-test wiring, in its state visit's order.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
#[schema(prefix = "w->")]
pub struct StWire {
    /// The board's wiring.
    #[skip(wiring)]
    pub wiring: PinWiring,
    /// The TESTIF latches.
    #[state]
    pub testif: TestIf,
    /// Reads of a sensed line.
    #[state]
    pub n_line_sense: u64,
    /// ...that followed a closed loop.
    #[state]
    pub n_line_follow: u64,
    /// MBUS SR reads in pin-direct mode.
    #[state]
    pub n_mbus_direct_reads: u64,
}

/// The `upp.stwire` section's version.
pub const STATE_VERSION: u32 = 2;
/// The section's leaf (`upp.stwire` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("stwire", STATE_VERSION);

impl StWire {
    /// A fresh wiring: TESTIF at its reset values, nothing counted. The node installs the hook.
    #[must_use]
    pub const fn new(wiring: PinWiring) -> StWire {
        StWire {
            wiring,
            testif: TestIf::new(),
            n_line_sense: 0,
            n_line_follow: 0,
            n_mbus_direct_reads: 0,
        }
    }

    fn line_active(&self, line: u8) -> bool {
        let (word, bit) = if line < 12 {
            (self.testif.tif[(TIFCTLPC / 2) as usize], u32::from(line))
        } else {
            (self.testif.tif[(TIFCTHPC / 2) as usize], u32::from(line) - 12)
        };
        bit < 32 && (u32::from(word) >> bit) & 1 != 0
    }

    fn mbus_direct<P: PupPort + ?Sized>(pup: &P) -> bool {
        (pup.reg(MBUS_CR2) >> 9) & 1 != 0
    }

    fn mbus_tx<P: PupPort + ?Sized>(pup: &P) -> u8 {
        if StWire::mbus_direct(pup) {
            ((pup.reg(MBUS_SR) >> 7) & 1) as u8
        } else {
            1
        }
    }

    /// The level the UPP drives on `pin`.
    fn upp_out_level<P: PupPort + ?Sized>(&self, pin: &str, pup: &P) -> u8 {
        let pw = &self.wiring;
        if pw.mbus_tx == Some(pin) {
            return StWire::mbus_tx(pup);
        }
        for l in pw.line.iter() {
            if !l.upp_in && l.pin == pin && self.line_active(l.line) {
                return u8::from(pup.out(u32::from(l.genio)));
            }
        }
        0
    }

    /// The level a companion input pin sees.
    fn uem_in<P: PupPort + ?Sized>(&self, upin: &str, pup: &P) -> u8 {
        for n in self.wiring.net.iter() {
            if n.peer_pin == upin {
                return self.upp_out_level(n.upp_pin, pup);
            }
        }
        0
    }

    /// Whether loop `p` is on: every enable holds, and its gate, if it has one, is at its level.
    fn loop_on<P: PupPort + ?Sized, U: UemPort + ?Sized>(&self, p: &PwLoop, pup: &P, uem: &U) -> bool {
        for c in p.cond.iter() {
            let r = u32::from(c.reg & 31);
            let v = match c.device {
                None => uem.reg(r),
                Some(d) => uem.reg_at(d, r),
            };
            if v & c.mask != c.eq {
                return false;
            }
        }
        match p.gate {
            None | Some("") => true,
            Some(g) => self.uem_in(g, pup) == p.gate_level,
        }
    }

    /// The level a companion output pin drives (the first loop that drives it decides).
    fn uem_out<P: PupPort + ?Sized, U: UemPort + ?Sized>(&self, upin: &str, fol: &mut bool, pup: &P, uem: &U) -> u8 {
        for p in self.wiring.loops.iter() {
            if p.to != upin {
                continue;
            }
            if self.loop_on(p, pup, uem) {
                *fol = true;
                return self.uem_in(p.from, pup);
            }
            return p.idle;
        }
        0
    }

    /// The level a UPP input pin reads.
    fn upp_in_level<P: PupPort + ?Sized, U: UemPort + ?Sized>(
        &self,
        pin: &str,
        fol: &mut bool,
        pup: &P,
        uem: &U,
    ) -> u8 {
        for n in self.wiring.net.iter() {
            if n.upp_pin == pin {
                return self.uem_out(n.peer_pin, fol, pup, uem);
            }
        }
        self.wiring.genio_float_level
    }

    /// The PUP's read filter: a PSTRn read has its active sensed lines replaced by the board's levels; an MBUS SR read
    /// has bit 6 replaced by the RX pad, in pin-direct mode and in USART mode alike (the NHM-7's 06.20 reads it before
    /// a frame's first byte, `0x012D6FF6`, and waits for the bus-idle interrupt while it is low \[C:fw\]); outside
    /// pin-direct mode the TX pad idles high.
    pub fn read_filter<P: PupPort + ?Sized, U: UemPort + ?Sized>(&mut self, off: u32, v: u16, pup: &P, uem: &U) -> u16 {
        let bank = match off {
            PSTR1 => Some(0u32),
            PSTR2 => Some(1),
            PSTR3 => Some(2),
            _ => None,
        };
        let mut v = v;
        if let Some(bank) = bank {
            let pw = &self.wiring;
            for l in pw.line.iter() {
                if !l.upp_in || u32::from(l.genio) / BANK_PINS != bank || !self.line_active(l.line) {
                    continue;
                }
                let mut fol = false;
                let lvl = self.upp_in_level(l.pin, &mut fol, pup, uem);
                self.n_line_sense = self.n_line_sense.wrapping_add(1);
                if fol {
                    self.n_line_follow = self.n_line_follow.wrapping_add(1);
                }
                let b = u32::from(l.genio) % BANK_PINS;
                v = ((u32::from(v) & !(1 << b)) | (u32::from(lvl) << b)) as u16;
            }
        } else if off == MBUS_SR
            && let Some(rx_pin) = self.wiring.mbus_rx
        {
            let mut fol = false;
            let rx = self.upp_in_level(rx_pin, &mut fol, pup, uem);
            v = ((u32::from(v) & !0x40) | (u32::from(rx) << 6)) as u16;
            if StWire::mbus_direct(pup) {
                self.n_mbus_direct_reads = self.n_mbus_direct_reads.wrapping_add(1);
            }
        }
        v
    }

    /// The wiring's report: a `stwire:` line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let t = &self.testif.tif;
        writeln!(
            f,
            "stwire: lines={} nets={} loops={} line-sense={} followed={} mbus-direct-reads={} tif={:04X} {:04X} \
             {:04X} {:04X} ctlpc={:04X} cthpc={:04X}",
            self.wiring.line.len(),
            self.wiring.net.len(),
            self.wiring.loops.len(),
            self.n_line_sense,
            self.n_line_follow,
            self.n_mbus_direct_reads,
            t[0],
            t[1],
            t[2],
            t[3],
            t[6],
            t[7]
        )
    }
}
