// SPDX-License-Identifier: MPL-2.0

//! PUP at `0x06010200`: the GenIO pin banks, with the MBUS and GenIO USARTs as plain latches.
//!
//! The firmware drives GenIO from tables \[C\]. The 04.08 pin table holds 8 bytes per pin, and each bank table lists
//! set, clear, status, direction and pull registers: pins 0-15 PSR1/PCR1/PSTR1/DCR1/PUPDR1, 16-31 the `2` set, 32-33
//! PSR3/PCR3/PSTR3/DCR3; pins 34-45 are UIF's ports. `hw_io_set` writes `1 << bit` to SET for a high and to CLEAR for a
//! low; `hw_io_get` reads STATUS and tests the bit.
//!
//! The model keeps one output latch per bank. STATUS reads the latch, except on bits the board drives
//! ([`Pup::set_input`]). The self-tests need this: they restore the LCD reset line from STATUS, so a STATUS that read 0
//! would drive it low. A direction bit of 1 is an output (the 3220's cover driver and its pins' set-up \[C:run\]). The
//! direction registers are latches, read only by a board whose lines follow them ([`Pup::driven`]). The board sees the
//! pins through [`PupPorts`]; where it fits the accessory line's engine ([`accline`]), that engine alone answers its
//! registers.
//!
//! GenIO interrupt lines: eight, each routed to one of sixteen candidate pins by a 4-bit selector (lines 0–3 in
//! `PUPGENIOPISR1`, 4–7 in `PUPGENIOPISR2` \[C:fw\]) and each with a 2-bit mode in `PUPGENIOESR`. Line *n* is the
//! CTSI's source `0x418` − *n*, group 3's bit *n* \[D\]. The 3220's 04.94 writes mode 2 for line 5 at bits 6–7 and for
//! line 6 at bits 8–9 \[C:run\], so a line's mode sits at bits 2(*n* − 2) for lines 2–7 \[D: two points\]; lines 0 and
//! 1's are \[U\]. A pin whose level the board changes ([`Pup::drive`]) raises each line routed to it in [`MODE_EDGES`];
//! only [`LINE_ROUTES`]'s candidates are known. The seven verified builds write none of the three registers in a 400
//! M-step boot \[C:run\].

pub mod accline;

use ngfxe_emu_bus::{Contract, Device, Fidelity, RegRead, RegSpec, RegTable, RegWrite, Rung, Slot};
use ngfxe_emu_core::{Access, Ctx, Effects, NetId, ResetKind, Width};

use self::accline::AccLinePort;

/// The block's base \[C\].
pub const BASE: u32 = 0x0601_0200;
/// The block's window in bytes (the access-control table's size) \[C\].
pub const SPAN: u32 = 0x50;
/// Halfword slots.
pub const NREGS: usize = (SPAN >> 1) as usize;
/// GenIO banks.
pub const BANKS: usize = 3;
/// GenIO pins a bank: pin `p` is bank `p / BANK_PINS`'s bit `p % BANK_PINS`.
pub const BANK_PINS: u32 = 16;
/// GenIO pins addressable through the banks (0..47).
pub const PINS: usize = BANKS * BANK_PINS as usize;

/// `PUPCR`.
pub const PUPCR: u32 = 0x00;
/// `PUPGENIOPSR1`: bank 0 set.
pub const PSR1: u32 = 0x02;
/// `PUPGENIOPCR1`: bank 0 clear.
pub const PCR1: u32 = 0x04;
/// `PUPGENIOPSR2`.
pub const PSR2: u32 = 0x06;
/// `PUPGENIOPCR2`.
pub const PCR2: u32 = 0x08;
/// `PUPGENIOPSTR1`: bank 0 status.
pub const PSTR1: u32 = 0x0A;
/// `PUPGENIOPSTR2`.
pub const PSTR2: u32 = 0x0C;
/// `PUPMBUSUSARTCR2`.
pub const MBUS_CR2: u32 = 0x1C;
/// `PUPMBUSUSARTSR`.
pub const MBUS_SR: u32 = 0x1E;
/// `PUPGENIOPSR3`.
pub const PSR3: u32 = 0x2C;
/// `PUPGENIOPCR3`.
pub const PCR3: u32 = 0x2E;
/// `PUPGENIOPSTR3`.
pub const PSTR3: u32 = 0x30;
/// `PUPGENIODCR1`: bank 0's direction (a bit of 1 is an output).
pub const DCR1: u32 = 0x0E;
/// `PUPGENIODCR2`: bank 1's direction.
pub const DCR2: u32 = 0x10;
/// `PUPGENIODCR3`: bank 2's direction.
pub const DCR3: u32 = 0x32;
/// The banks' direction registers, bank by bank.
const DCR: [u32; BANKS] = [DCR1, DCR2, DCR3];
/// The banks' status registers, bank by bank.
const PSTR: [u32; BANKS] = [PSTR1, PSTR2, PSTR3];
/// `PUPGENIOESR`: the GenIO interrupt lines' 2-bit modes.
pub const ESR: u32 = 0x16;
/// `PUPGENIOPISR1`: lines 0–3's 4-bit pin selectors.
pub const PISR1: u32 = 0x18;
/// `PUPGENIOPISR2`: lines 4–7's.
pub const PISR2: u32 = 0x1A;

/// The GenIO interrupt lines.
pub const LINES: usize = 8;
/// A line's mode that raises on either edge of its pin \[C:run\]; the other modes are \[U\]. The keyboard server reads
/// the select key's pin on each raise and tells a press from a release by its level: with a raise on the fall alone,
/// the 3220's 04.94 holds select down for ever.
pub const MODE_EDGES: u16 = 2;

/// One candidate of a GenIO interrupt line's selector.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct LineRoute {
    /// The line, 0–7.
    pub line: u8,
    /// The selector's value.
    pub slot: u8,
    /// The GenIO pin it routes the line to.
    pub pin: u8,
}

/// The known candidates of the UPP8M's 8 × 16 (the firmware's routing table): line 5's slot 14 is GenIO 0, the
/// 3220's select key \[C:run: the keypad's pin driver routes it so, 04.94 `0x010CF2DB`\]; line 6's slot 1 is GenIO 25,
/// the cover's interrupt \[C:run: the cover's driver, 04.94 `0x010F44DF`; C:fw the pin\].
pub const LINE_ROUTES: [LineRoute; 2] = [
    LineRoute {
        line: 5,
        slot: 14,
        pin: 0,
    },
    LineRoute {
        line: 6,
        slot: 1,
        pin: 25,
    },
];

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section leaf (`upp.pup` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("pup", STATE_VERSION);

/// The board around the pins (`docs/architecture/machine.md#ports`). Every method runs inside the PUP register access
/// that caused it, so a handler's raises and posts are that access's effects, in order. A changed latch is told pin by
/// pin, ascending.
pub trait PupPorts {
    /// GenIO `pin`'s output latch changed to `level`: the runner's GenIO observer (the LCD reset line, the camera's CE,
    /// the IrDA transceiver's SD).
    fn on_pin(&mut self, pin: u32, level: bool, fx: &mut Effects);
    /// Called after `on_pin` for the same pin: a part on the pads (the UPP boards' FM tuner), which may drive a pad back
    /// into `pup` ([`Pup::set_input`]).
    fn on_pin_wiring(&mut self, pin: u32, level: bool, pup: &mut Pup, fx: &mut Effects);
    /// The board's filter over a STATUS (PSTRn) or MBUS SR read at `off` with chip value `v`: the board decides what a
    /// routed input pad reads (the self-test wiring, `crate::stwire`). `None` keeps the chip's value.
    fn rd_filter(&mut self, off: u32, v: u16, pup: &Pup) -> Option<u16>;
    /// Called after every register write, once the latch's observers have run. Board lines that follow the pins'
    /// directions as well as their latches (an open-drain bus shared with a peer, such as the 3220's cover's) may drive
    /// their levels back into `pup` ([`Pup::set_input`], [`Pup::drive`]). Does nothing by default.
    fn after_write(&mut self, pup: &mut Pup, fx: &mut Effects) {
        let _ = (pup, fx);
    }
    /// The accessory line's engine, where the board fits one; it alone answers its registers ([`accline::is_reg`]).
    /// `None` (the default): PUP's latches answer them.
    fn accline(&mut self) -> Option<&mut dyn AccLinePort> {
        None
    }
}

/// No board: no observer, no filter.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NoBoard;

impl PupPorts for NoBoard {
    fn on_pin(&mut self, _: u32, _: bool, _: &mut Effects) {}
    fn on_pin_wiring(&mut self, _: u32, _: bool, _: &mut Pup, _: &mut Effects) {}
    fn rd_filter(&mut self, _: u32, _: u16, _: &Pup) -> Option<u16> {
        None
    }
}

/// What a handler owes the ports once the table has returned (see [`Pup::write_with`]).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
enum Owed {
    #[default]
    Nothing,
    /// `set_out(bank, newv)`: the latch changes and the observers run, pin by pin.
    SetOut { bank: usize, newv: u16 },
    /// The read filter over a value read at `off`.
    Filter { off: u32 },
}

/// PUP.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "p->")]
pub struct Pup {
    /// The latch of every register, indexed `off >> 1`.
    #[state]
    pub reg: [u16; NREGS],
    /// The output latch per bank.
    #[state]
    pub out: [u16; BANKS],
    /// Levels the board drives ...
    #[schema(name = "p->in")]
    #[state]
    pub input: [u16; BANKS],
    /// ... on these bits.
    #[state]
    pub in_mask: [u16; BANKS],
    /// Set-register writes.
    #[state]
    pub n_set: u64,
    /// Clear-register writes.
    #[state]
    pub n_clr: u64,
    /// Status-register reads.
    #[state]
    pub n_status_reads: u64,
    /// Latch changes per pin.
    #[state]
    pub n_edges: [u64; PINS],
    #[skip(transient)]
    owed: Owed,
    /// The GenIO interrupt lines' nets (the node's wiring: CTSI `0x418` − *n* on the UPP8M); `None`: not wired, no line
    /// raises.
    #[skip(wiring)]
    lines: Option<[NetId; LINES]>,
}

impl Default for Pup {
    fn default() -> Self {
        Pup::new()
    }
}

impl Pup {
    /// A fresh block: everything zero.
    #[must_use]
    pub const fn new() -> Pup {
        Pup {
            reg: [0; NREGS],
            out: [0; BANKS],
            input: [0; BANKS],
            in_mask: [0; BANKS],
            n_set: 0,
            n_clr: 0,
            n_status_reads: 0,
            n_edges: [0; PINS],
            owed: Owed::Nothing,
            lines: None,
        }
    }

    /// Wires GenIO interrupt line *n* to `nets[n]`, which [`Pup::drive`] raises.
    pub const fn wire_lines(&mut self, nets: [NetId; LINES]) {
        self.lines = Some(nets);
    }

    /// GenIO interrupt line `line`'s pin, its selector's value looked up in [`LINE_ROUTES`]; `None` for an unknown
    /// candidate.
    #[must_use]
    pub fn line_pin(&self, line: usize) -> Option<u32> {
        let (off, shift) = if line < 4 {
            (PISR1, 4 * line)
        } else {
            (PISR2, 4 * (line - 4))
        };
        let slot = (self.reg[(off >> 1) as usize] >> shift) & 0xF;
        LINE_ROUTES
            .iter()
            .find(|r| usize::from(r.line) == line && u16::from(r.slot) == slot)
            .map(|r| u32::from(r.pin))
    }

    /// GenIO interrupt line `line`'s mode; `None` for lines 0 and 1, whose field is unknown.
    #[must_use]
    pub fn line_mode(&self, line: usize) -> Option<u16> {
        (2..LINES)
            .contains(&line)
            .then(|| (self.reg[(ESR >> 1) as usize] >> (2 * (line - 2))) & 3)
    }

    /// The board drives GenIO `pin` to `level` from outside the chip (a key: pressed low, released high). It acts as
    /// [`Pup::set_input`] with the pin driven, and a change of level raises each GenIO interrupt line routed to the pin
    /// in [`MODE_EDGES`]. It runs outside a register access, so the caller drains the raises.
    pub fn drive(&mut self, pin: u32, level: bool, fx: &mut Effects) {
        let was = self.level(pin);
        self.set_input(pin, true, level);
        if was == self.level(pin) {
            return;
        }
        let Some(nets) = self.lines else {
            return;
        };
        for (line, net) in nets.iter().enumerate() {
            if self.line_pin(line) == Some(pin) && self.line_mode(line) == Some(MODE_EDGES) {
                fx.raise(*net);
            }
        }
    }

    /// Bank `bank`'s STATUS: the latch, except on the bits the board drives.
    #[must_use]
    pub const fn status(&self, bank: usize) -> u16 {
        (self.out[bank] & !self.in_mask[bank]) | (self.input[bank] & self.in_mask[bank])
    }

    /// The bank's latch becomes `newv`; each changed pin, ascending, is counted and told to `on_pin` then
    /// `on_pin_wiring`. The observers see the new latch.
    fn set_out<P: PupPorts + ?Sized>(&mut self, bank: usize, newv: u16, ports: &mut P, fx: &mut Effects) {
        let old = self.out[bank];
        self.out[bank] = newv;
        let mut changed = old ^ newv;
        let mut b = 0u32;
        while changed != 0 && b < BANK_PINS {
            if changed & 1 != 0 {
                let pin = bank as u32 * BANK_PINS + b;
                let level = (newv >> b) & 1 != 0;
                self.n_edges[pin as usize] += 1;
                ports.on_pin(pin, level, fx);
                ports.on_pin_wiring(pin, level, self, fx);
            }
            b += 1;
            changed >>= 1;
        }
    }

    // the banks' set, clear and status registers: one handler per kind, generic over the bank `B`

    /// A set or clear register's read: the bank's output latch.
    fn rd_out<const B: usize>(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.out[B])
    }

    /// The set register's write (write-one-to-set): latched, counted, and the new latch owed to the ports.
    fn wr_set<const B: usize>(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.reg[(a.off >> 1) as usize] = v as u16;
        self.n_set += 1;
        self.owed = Owed::SetOut {
            bank: B,
            newv: self.out[B] | v as u16,
        };
    }

    /// The clear register's write (write-one-to-clear): latched, counted, and the new latch owed to the ports.
    fn wr_clr<const B: usize>(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.reg[(a.off >> 1) as usize] = v as u16;
        self.n_clr += 1;
        self.owed = Owed::SetOut {
            bank: B,
            newv: self.out[B] & !(v as u16),
        };
    }

    /// The status register's read: the bank's levels ([`Pup::status`]), counted, the board's filter owed.
    fn rd_stat<const B: usize>(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_status_reads += 1;
        self.owed = Owed::Filter { off: PSTR[B] };
        u32::from(self.status(B))
    }

    /// A plain latch's read: the register at the access's offset.
    fn rd_latch(&mut self, a: &Access, _: &mut Effects) -> u32 {
        u32::from(self.reg[(a.off >> 1) as usize])
    }

    /// A plain latch's write: into the register at the access's offset.
    fn wr_latch(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.reg[(a.off >> 1) as usize] = v as u16;
    }

    /// `PUPMBUSUSARTSR`: a latch whose read passes through the board's filter (pin-direct MBUS).
    fn rd_msr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.owed = Owed::Filter { off: MBUS_SR };
        u32::from(self.reg[(MBUS_SR >> 1) as usize])
    }

    fn wr_msr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[(MBUS_SR >> 1) as usize] = v as u16;
    }

    /// The MBUS command starts on bit 15. Until transfer timing is modelled, it is complete at readback.
    fn wr_mcr2(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[(MBUS_CR2 >> 1) as usize] = v as u16 & !0x8000;
    }

    /// A read with the board wired. The table dispatches, then a STATUS or MBUS SR read's value passes through the
    /// board's filter here; nothing runs between the reader and the filter, so the access keeps its order.
    ///
    /// Where the board fits the accessory line's engine ([`PupPorts::accline`]), the engine answers its registers.
    pub fn read_with<P: PupPorts + ?Sized>(&mut self, a: &Access, fx: &mut Effects, ports: &mut P) -> u32 {
        if accline::is_reg(a.off)
            && let Some(l) = ports.accline()
        {
            return u32::from(l.read(a.off));
        }
        self.owed = Owed::Nothing;
        let v = REGS.read(self, a, fx);
        match core::mem::take(&mut self.owed) {
            Owed::Filter { off } => match ports.rd_filter(off, v as u16, self) {
                Some(f) => u32::from(f),
                None => v,
            },
            _ => v,
        }
    }

    /// A write with the board wired: a set or clear register's latch change runs its observers here, pin by pin, as the
    /// write's last step inside the access.
    ///
    /// Where the board fits the accessory line's engine ([`PupPorts::accline`]), the engine takes its registers' writes
    /// at the access's node tick ([`crate::clock::ticks`]).
    pub fn write_with<P: PupPorts + ?Sized>(&mut self, a: &Access, value: u32, fx: &mut Effects, ports: &mut P) {
        if accline::is_reg(a.off)
            && let Some(l) = ports.accline()
        {
            l.write(a.off, value as u16, crate::clock::ticks(a.time), fx);
            return;
        }
        self.owed = Owed::Nothing;
        REGS.write(self, a, value, fx);
        if let Owed::SetOut { bank, newv } = core::mem::take(&mut self.owed) {
            self.set_out(bank, newv, ports, fx);
        }
        ports.after_write(self, fx);
    }

    /// Drives GenIO `pin` from outside the chip; `driven = false` releases it, and its status reads the output latch.
    pub const fn set_input(&mut self, pin: u32, driven: bool, level: bool) {
        if pin as usize >= PINS {
            return;
        }
        let bank = (pin / BANK_PINS) as usize;
        let m = 1u16 << (pin % BANK_PINS);
        if driven {
            self.in_mask[bank] |= m;
        } else {
            self.in_mask[bank] &= !m;
        }
        if level {
            self.input[bank] |= m;
        } else {
            self.input[bank] &= !m;
        }
    }

    /// The level a STATUS read of `pin` would return.
    #[must_use]
    pub const fn level(&self, pin: u32) -> bool {
        if pin as usize >= PINS {
            return false;
        }
        (self.status((pin / BANK_PINS) as usize) >> (pin % BANK_PINS)) & 1 != 0
    }

    /// How the chip drives `pin`: `Some(latch)` while its direction bit makes it an output, `None` while it is an input.
    /// An open-drain line's level follows it ([`PupPorts::after_write`]).
    #[must_use]
    pub const fn driven(&self, pin: u32) -> Option<bool> {
        if pin as usize >= PINS {
            return None;
        }
        let bank = (pin / BANK_PINS) as usize;
        let dcr = DCR[bank];
        let bit = pin % BANK_PINS;
        if (self.reg[(dcr >> 1) as usize] >> bit) & 1 != 0 {
            Some((self.out[bank] >> bit) & 1 != 0)
        } else {
            None
        }
    }

    /// A side-effect-free read of the latches and the status, unfiltered; `accline`, where fitted, answers its
    /// registers.
    #[must_use]
    pub fn peek_with(&self, off: u32, accline: Option<&dyn AccLinePort>) -> u32 {
        if accline::is_reg(off)
            && let Some(l) = accline
        {
            return u32::from(l.read(off));
        }
        u32::from(match off {
            PSR1 | PCR1 => self.out[0],
            PSR2 | PCR2 => self.out[1],
            PSR3 | PCR3 => self.out[2],
            PSTR1 => self.status(0),
            PSTR2 => self.status(1),
            PSTR3 => self.status(2),
            _ if ((off >> 1) as usize) < NREGS => self.reg[(off >> 1) as usize],
            _ => 0,
        })
    }

    /// The output latch of `pin`.
    #[must_use]
    pub const fn out(&self, pin: u32) -> bool {
        if pin as usize >= PINS {
            return false;
        }
        (self.out[(pin / BANK_PINS) as usize] >> (pin % BANK_PINS)) & 1 != 0
    }

    /// The block's report: one line (`genio …`).
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        write!(
            f,
            "genio     out1=0x{:04X} out2=0x{:04X} out3=0x{:04X}  set={} clr={} status-reads={}  edges:",
            self.out[0], self.out[1], self.out[2], self.n_set, self.n_clr, self.n_status_reads
        )?;
        let mut any = false;
        for (i, n) in self.n_edges.iter().enumerate() {
            if *n != 0 {
                write!(f, " {i}:{n}")?;
                any = true;
            }
        }
        writeln!(f, "{}", if any { "" } else { " none" })
    }
}

/// One named slot of the table.
const fn slot(off: u32, name: &'static str, rung: Rung, rd: RegRead<Pup>, wr: RegWrite<Pup>) -> Slot<Pup> {
    Slot::Reg(RegSpec {
        off: off as u16,
        name,
        rung,
        contract: Contract::Off,
        read: Some(rd),
        write: Some(wr),
        legal_mask: 0xFFFF,
    })
}

/// The table's slots: the GenIO set, clear and status registers at L1, every other register a latch. `+0x34..+0x4E`
/// have no names, but the firmware read-modify-writes them (`0x013716B8`, `0x016E4A1A..`), so they are latches too.
const SLOTS: [Slot<Pup>; NREGS] = [
    slot(PUPCR, "PUPCR", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(PSR1, "PUPGENIOPSR1", Rung::L1, Pup::rd_out::<0>, Pup::wr_set::<0>),
    slot(PCR1, "PUPGENIOPCR1", Rung::L1, Pup::rd_out::<0>, Pup::wr_clr::<0>),
    slot(PSR2, "PUPGENIOPSR2", Rung::L1, Pup::rd_out::<1>, Pup::wr_set::<1>),
    slot(PCR2, "PUPGENIOPCR2", Rung::L1, Pup::rd_out::<1>, Pup::wr_clr::<1>),
    slot(PSTR1, "PUPGENIOPSTR1", Rung::L1, Pup::rd_stat::<0>, Pup::wr_latch),
    slot(PSTR2, "PUPGENIOPSTR2", Rung::L1, Pup::rd_stat::<1>, Pup::wr_latch),
    slot(DCR1, "PUPGENIODCR1", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(DCR2, "PUPGENIODCR2", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x12, "PUPGENIOPUPDR1", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x14, "PUPGENIOPUPDR2", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(ESR, "PUPGENIOESR", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(PISR1, "PUPGENIOPISR1", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(PISR2, "PUPGENIOPISR2", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(MBUS_CR2, "PUPMBUSUSARTCR2", Rung::L1, Pup::rd_latch, Pup::wr_mcr2),
    slot(MBUS_SR, "PUPMBUSUSARTSR", Rung::L0, Pup::rd_msr, Pup::wr_msr),
    slot(0x20, "PUPMBUSUSARTCR1", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x22, "PUPMBUSUSARTDR", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x24, "PUPGENIOUSARTCR2", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x26, "PUPGENIOUSARTSR", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x28, "PUPGENIOUSARTCR1", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x2A, "PUPGENIOUSARTDR", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(PSR3, "PUPGENIOPSR3", Rung::L1, Pup::rd_out::<2>, Pup::wr_set::<2>),
    slot(PCR3, "PUPGENIOPCR3", Rung::L1, Pup::rd_out::<2>, Pup::wr_clr::<2>),
    slot(PSTR3, "PUPGENIOPSTR3", Rung::L1, Pup::rd_stat::<2>, Pup::wr_latch),
    slot(DCR3, "PUPGENIODCR3", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x34, "PUP+0x34", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x36, "PUP+0x36", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x38, "PUP+0x38", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x3A, "PUP+0x3A", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x3C, "PUP+0x3C", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x3E, "PUP+0x3E", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x40, "PUP+0x40", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x42, "PUP+0x42", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x44, "PUP+0x44", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x46, "PUP+0x46", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x48, "PUP+0x48", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x4A, "PUP+0x4A", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x4C, "PUP+0x4C", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x4E, "PUP+0x4E", Rung::L0, Pup::rd_latch, Pup::wr_latch),
];

/// The register table.
pub const REGS: RegTable<Pup> = RegTable::new("PUP", &SLOTS);

/// The self-test wiring's view of the PUP ([`crate::stwire::PupPort`]): the output latches and the register latches.
/// The `&Pup` handed to [`PupPorts::rd_filter`] is the view `StWire::read_filter` takes.
impl crate::stwire::PupPort for Pup {
    fn out(&self, pin: u32) -> bool {
        Pup::out(self, pin)
    }

    fn reg(&self, off: u32) -> u16 {
        self.reg.get((off >> 1) as usize).copied().unwrap_or(0)
    }
}

impl Device for Pup {
    const FIDELITY: Fidelity = Fidelity {
        device: "PUP",
        rung: Rung::L1,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.read_with(a, fx, &mut NoBoard)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.write_with(a, value, fx, &mut NoBoard);
    }

    /// The latches and the status, unfiltered ([`Pup::peek_with`], no engine fitted).
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(self.peek_with(off, None))
    }

    /// A reset: the latches go low without firing the observers (a reset is not a pin edge the firmware drove, and the
    /// board decides each pin's power-on level). The board's inputs and the counters stay.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reg = [0; NREGS];
        self.out = [0; BANKS];
    }
}
