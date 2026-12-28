// SPDX-License-Identifier: MPL-2.0

//! PUP at `0x06010200`: the GenIO pin banks, the MBUS USART's sending side and its two interrupt lines, and the GenIO
//! USART as plain latches.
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
//! A clear register reads 0 \[D\]. What is read: the modem DSP turns GenIO 27, its request for the sound link's clock,
//! off with `PUPGENIOPCR2 |= 0x0800` \[C:fw: the 7710's V2.300 at DSP address `0x844DF2`, the 9500's V 4.55.01 at
//! `0x84543A`\], each time it resets the radio chip, while the MCU may hold its request line to the application engine,
//! GenIO 21, high in the same bank \[C:run\]. What follows: the register does not read as the latch, for then this
//! write would take every high pin of the bank down with the one meant. The firmware does not tell a 0 from the value
//! last written; 0 is the plainer of the two \[S\]. What a set register reads is \[U\]: it gives the latch, which a
//! read-modify-write turns into the same pins as 0 would.
//!
//! GenIO interrupt lines: eight, each routed to one of sixteen candidate pins by a 4-bit selector (lines 0–3 in
//! `PUPGENIOPISR1`, 4–7 in `PUPGENIOPISR2` \[C:fw\]; the candidates are [`route`]'s) and each with a 2-bit mode in
//! `PUPGENIOESR`. Line *n* is the CTSI's source `0x418` − *n*, group 3's bit *n* \[D\]. A line's mode sits at bits
//! 2(*n* − 2) for lines 2–7 \[C:fw: the routine that sets a source's mode to 2, the 6020's 05.22 `0x0117B0AA`\],
//! and the 2300's 8.11 writes bits 0–11 in one go, mode 1 for each of its six key lines \[C:fw\]. Lines 0 and 1's
//! are \[U\] ([`Pup::wire_low_edges`]). A pin whose level the board changes ([`Pup::drive`]) raises each line routed to it, in [`MODE_EDGES`]
//! on either edge, in [`MODE_FALL`] when it falls and, where the node says so ([`Pup::wire_rise`]), in [`MODE_RISE`]
//! when it rises. The seven verified builds write none of the three registers in a 400 M-step boot \[C:run\]; TIKU's
//! 05.50 routes two lines at its Bluetooth port's start.
//!
//! The MBUS USART ([`mbus`]) \[C:fw: the NHM-7's 06.20 driver, `0x012D6F94..0x012D7210`, and its link layer's
//! handlers, `0x012C8FDC` and `0x012C902C`\]. The driver turns the USART on with CR1 bits 2:1 last, after the baud and
//! the idle time (CTSI `+0x46`, `+0x11A`). It starts a frame by unmasking the bus-idle interrupt; that handler turns
//! receiving on and transmitting off, ends the receiver's frame, and sends the first byte if SR bit 6 (the bus line)
//! reads high, else it waits for the next idle. It writes the byte to DR and turns transmitting on; the USART's
//! interrupt then comes for each byte sent (SR bit 4), whose handler writes the next, and for each byte received (SR
//! bit 5), whose handler unmasks the bus-idle interrupt again and, while sending, drops the byte: the single-wire bus
//! brings the phone's own bytes back. After the last byte it turns transmitting off; the next bus idle ends the frame.
//! Modelled: SR bit 6 reads the line in either mode (`crate::stwire`); a byte goes out at once and comes back at once
//! ("until transfer timing is modelled", as CR2's command); CR2's enables and SR's error bits as the driver uses them;
//! both lines are levels the node's wiring routes ([`Pup::wire_mbus`]). The bus is idle whenever the USART is on, since
//! a byte takes no time and no peer talks: the idle time is not counted, and no byte from elsewhere or error arrives.
//! The released UPP phones use the USART only for the pin-direct self-test and never turn it on \[C:run: 6220, 6610i,
//! 7250i, 3220, 5140 and 3100, 400 M steps\], so their lines stay low.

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
/// `PUPMBUSUSARTCR1`.
pub const MBUS_CR1: u32 = 0x20;
/// `PUPMBUSUSARTDR`.
pub const MBUS_DR: u32 = 0x22;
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

/// The MBUS USART's bits the model uses \[C:fw: the NHM-7's 06.20 driver, its tests at `0x012D6FF6`, `0x012D71C2`,
/// `0x012D71E4` and `0x012D71FA`\].
pub mod mbus {
    /// SR bits 2:0: the receiver's errors; writing 1 clears one (the driver's `SR |= 7` before it turns receiving on,
    /// `0x012D7016`) \[D\]. None is raised here.
    pub const SR_ERRORS: u16 = 0x0007;
    /// SR bit 4: the byte written to DR has gone out (the interrupt's transmit case).
    pub const SR_SENT: u16 = 0x0010;
    /// SR bit 5: a byte received, in DR; reading DR clears it (the interrupt's receive case).
    pub const SR_RECEIVED: u16 = 0x0020;
    /// SR bit 6: the bus line's level, read before a frame's first byte (1: idle).
    pub const SR_LINE: u16 = 0x0040;
    /// CR2 bit 3: turns the transmit case's enable off (after a frame's last byte, `0x012D703E`).
    pub const CR2_TX_OFF: u16 = 0x0008;
    /// CR2 bit 4: turns the receive and error cases' enable off (a frame received or broken, `0x012D7036`).
    pub const CR2_RX_OFF: u16 = 0x0010;
    /// CR2 bit 9: pin-direct mode, the self-test's (`crate::stwire`).
    pub const CR2_DIRECT: u16 = 0x0200;
    /// CR2 bit 11: turns the transmit case's enable on, and reads it.
    pub const CR2_TX_ON: u16 = 0x0800;
    /// CR2 bit 12: turns the receive and error cases' enable on, and reads it.
    pub const CR2_RX_ON: u16 = 0x1000;
    /// CR2 bit 15: the reset command, complete at readback: both enables off, SR's cases cleared.
    pub const CR2_COMMAND: u16 = 0x8000;
    /// CR1 bits 2:1: the USART on, set last by the driver's set-up \[D: its order\].
    pub const CR1_ON: u16 = 0x0006;
}

/// The MBUS USART's known-limitations row: a byte takes no time and only the phone's own bytes come back; no error is
/// raised; the bus counts as idle whenever the USART is on (the idle interrupt as a level, inferred).
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[Fidelity {
    device: "mbus-usart",
    rung: Rung::L1,
    target: Rung::L2,
}];

/// The MBUS USART's two interrupt lines, as the node wires them ([`Pup::wire_mbus`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct MbusNets {
    /// The USART's interrupt: a byte sent, or one received, with its case enabled.
    pub usart: NetId,
    /// The bus-idle interrupt.
    pub idle: NetId,
}

/// The GenIO interrupt lines.
pub const LINES: usize = 8;
/// A line's mode that raises on either edge of its pin \[C:run\]. The keyboard server reads the select key's pin on
/// each raise and tells a press from a release by its level: with a raise on the fall alone, the 3220's 04.94 holds
/// select down for ever.
pub const MODE_EDGES: u16 = 2;
/// A line's mode that raises when its pin falls: what the 2300's 8.11 writes for its six key lines (`0x010E3BA0`).
/// Its engine chapter calls their interrupts falling edge ones \[C:fw\]. Mode 3 is \[U\].
pub const MODE_FALL: u16 = 1;
/// A line's mode that raises when its pin rises, on a die known to take mode 0 so ([`Pup::wire_rise`]) \[D: the 6600's
/// Bluetooth driver leaves its line's mode 0 and looks for the pin's low once it has served the module\].
pub const MODE_RISE: u16 = 0;

/// The GenIO pins the lines' selectors count over: banks 0 and 1 and bank 2's two, pins 0–33.
pub const LINE_PINS: u32 = 34;

/// The GenIO pin that GenIO interrupt line `line`'s selector `slot` names: a line's sixteen candidates start four pins
/// after the line before's and run on from the last pin to GenIO 0.
///
/// The firmware holds the candidates as a table, eight rows of sixteen pin numbers, and searches a line's row for a pin
/// to find its selector \[C:fw: the 6020's 05.22, table `0x0180F57C`, routine `0x010C9A10`\]. In all 35 builds read the
/// table is this rule, and so are the routes the 6230's 05.50 makes for its Bluetooth module's CTS and host wake-up
/// line at its port's start: line 2's slot 8, GenIO 16, and line 3's slot 0, GenIO 12 \[C:run: `0x54A50C`–`0x54A576`\].
/// The 2300's (UPP2M) six keys on GenIO pins follow it too: its 8.11 writes the six selectors (`0x010E3B72`,
/// `0x010E3B88`), and the engine chapter's keyboard table names each key's pin and line \[C:fw\] (`#`, `*`, Up, 0, 1
/// and the left soft key on lines 2 to 7: GenIO 20, 21, 25, 1, 27 and 28).
#[must_use]
pub const fn route(line: usize, slot: u16) -> u32 {
    (4 * line as u32 + slot as u32) % LINE_PINS
}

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
    /// [`MODE_RISE`] raises (the node's wiring); otherwise a line in it raises nothing.
    #[skip(wiring)]
    rise: bool,
    /// Lines 0 and 1, whose mode field is unknown, raise on either edge (the node's wiring); otherwise they raise
    /// nothing.
    #[skip(wiring)]
    low_edges: bool,
    /// The MBUS USART's interrupt lines' nets (the node's wiring); `None`: not wired, neither line raises.
    #[skip(wiring)]
    mbus: Option<MbusNets>,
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
            rise: false,
            low_edges: false,
            mbus: None,
        }
    }

    /// Wires GenIO interrupt line *n* to `nets[n]`, which [`Pup::drive`] raises.
    pub const fn wire_lines(&mut self, nets: [NetId; LINES]) {
        self.lines = Some(nets);
    }

    /// Has a line in [`MODE_RISE`] raise on its pin's rise.
    pub const fn wire_rise(&mut self) {
        self.rise = true;
    }

    /// Has lines 0 and 1 raise on either edge of their pins \[D: the 7610's Bluetooth driver takes its chip's CTS on
    /// line 1, writes no mode for it (`BC02_UART1.pdd`, `0x503EC4E4`), and its handler acts on the pin's level, high or
    /// low\].
    pub const fn wire_low_edges(&mut self) {
        self.low_edges = true;
    }

    /// Wires the MBUS USART's two interrupt lines, which a register write raises and lowers as they change and
    /// [`Pup::mbus_hold`] keeps up.
    pub const fn wire_mbus(&mut self, nets: MbusNets) {
        self.mbus = Some(nets);
    }

    /// Whether the MBUS USART is on: CR1's enables set, outside pin-direct mode.
    #[must_use]
    pub const fn mbus_on(&self) -> bool {
        let cr2 = self.reg[(MBUS_CR2 >> 1) as usize];
        cr2 & mbus::CR2_DIRECT == 0 && self.reg[(MBUS_CR1 >> 1) as usize] & mbus::CR1_ON != 0
    }

    /// The MBUS USART's two lines, `(usart, idle)`: the interrupt is high while a case is pending and enabled (a byte
    /// sent, with CR2 bit 11; a byte received or an error, with CR2 bit 12); the bus is idle whenever the USART is on (a
    /// byte takes no time, and no peer talks) \[D: the line as a level; the idle time is not counted\].
    #[must_use]
    pub const fn mbus_lines(&self) -> (bool, bool) {
        let on = self.mbus_on();
        let sr = self.reg[(MBUS_SR >> 1) as usize];
        let cr2 = self.reg[(MBUS_CR2 >> 1) as usize];
        let sent = sr & mbus::SR_SENT != 0 && cr2 & mbus::CR2_TX_ON != 0;
        let received = sr & (mbus::SR_RECEIVED | mbus::SR_ERRORS) != 0 && cr2 & mbus::CR2_RX_ON != 0;
        (on && (sent || received), on)
    }

    /// Raises a wired line that rose since `before` and lowers one that fell.
    fn mbus_follow(&self, before: (bool, bool), fx: &mut Effects) {
        let Some(n) = self.mbus else {
            return;
        };
        let after = self.mbus_lines();
        for (was, is, net) in [(before.0, after.0, n.usart), (before.1, after.1, n.idle)] {
            if is && !was {
                fx.raise(net);
            } else if was && !is {
                fx.lower(net);
            }
        }
    }

    /// Raises each wired line that is high. The lines are levels: an acknowledge at the CTSI clears the pending bit,
    /// and a line still high sets it again (the node calls this after a CTSIIIDR write).
    pub fn mbus_hold(&self, fx: &mut Effects) {
        let Some(n) = self.mbus else {
            return;
        };
        let (usart, idle) = self.mbus_lines();
        if usart {
            fx.raise(n.usart);
        }
        if idle {
            fx.raise(n.idle);
        }
    }

    /// GenIO interrupt line `line`'s pin, the one its selector names ([`route`]); `None` past the last line.
    #[must_use]
    pub fn line_pin(&self, line: usize) -> Option<u32> {
        let (off, shift) = match line {
            0..4 => (PISR1, 4 * line),
            4..LINES => (PISR2, 4 * (line - 4)),
            _ => return None,
        };
        Some(route(line, (self.reg[(off >> 1) as usize] >> shift) & 0xF))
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
    /// whose mode takes that edge. It runs outside a register access, so the caller drains the raises.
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
            let takes = match self.line_mode(line) {
                Some(MODE_EDGES) => true,
                Some(MODE_FALL) => !level,
                Some(MODE_RISE) => level && self.rise,
                None => self.low_edges,
                _ => false,
            };
            if takes && self.line_pin(line) == Some(pin) {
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

    /// A set register's read: the bank's output latch.
    fn rd_out<const B: usize>(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.out[B])
    }

    /// A clear register's read: 0, so that a read-modify-write clears the pins it names and no other (the block's own
    /// text above).
    fn rd_clr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        0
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

    /// `PUPMBUSUSARTSR`: a latch whose read passes through the board's filter (bit 6: the bus line, `crate::stwire`).
    fn rd_msr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.owed = Owed::Filter { off: MBUS_SR };
        u32::from(self.reg[(MBUS_SR >> 1) as usize])
    }

    /// A latch but for the USART's cases: an error clears where 1 is written, and the sent and received bits are the
    /// USART's (pin-direct mode's TX level, bit 7, stays a latch).
    fn wr_msr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        let old = self.reg[(MBUS_SR >> 1) as usize];
        let v = v as u16;
        let cases = mbus::SR_SENT | mbus::SR_RECEIVED;
        self.reg[(MBUS_SR >> 1) as usize] =
            (v & !(cases | mbus::SR_ERRORS)) | (old & cases) | (old & mbus::SR_ERRORS & !v);
    }

    /// A command register over a latch. The MBUS command starts on bit 15; until transfer timing is modelled, it is
    /// complete at readback, and it turns both enables off and clears SR's cases (the 7610's driver sets the rate,
    /// writes the bit and waits until it reads clear \[C:fw: 4.0421.4, `0x52998A76`-`0x52998A90`\]). Bits 12 and 11
    /// turn the receive and transmit enables on and bits 4 and 3 off; bits 12 and 11 read them \[D: the driver turns
    /// receiving on and transmitting off with two writes, 0x1000 then 8 (`0x012C8FE2`, `0x012C8FE6`), and its interrupt
    /// tests bits 12 and 11 as the enables\]. The other bits are latches (bit 9: pin-direct mode).
    fn wr_mcr2(&mut self, _: &Access, _: &mut Effects, v: u32) {
        use mbus::{CR2_COMMAND, CR2_RX_OFF, CR2_RX_ON, CR2_TX_OFF, CR2_TX_ON};
        let v = v as u16;
        let ons = CR2_RX_ON | CR2_TX_ON;
        let offs = CR2_RX_OFF | CR2_TX_OFF;
        let reset = v & CR2_COMMAND != 0;
        let kept = if reset {
            0
        } else {
            self.reg[(MBUS_CR2 >> 1) as usize] & ons
        };
        let ens = (kept | (v & ons)) & !((v & offs) << 8);
        self.reg[(MBUS_CR2 >> 1) as usize] = (v & !(CR2_COMMAND | ons | offs)) | ens;
        if reset {
            self.reg[(MBUS_SR >> 1) as usize] &= !(mbus::SR_SENT | mbus::SR_RECEIVED | mbus::SR_ERRORS);
        }
    }

    /// `PUPMBUSUSARTDR`'s read: the byte received; it clears SR bit 5.
    fn rd_mdr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.reg[(MBUS_SR >> 1) as usize] &= !mbus::SR_RECEIVED;
        u32::from(self.reg[(MBUS_DR >> 1) as usize])
    }

    /// `PUPMBUSUSARTDR`'s write: with the USART on, the byte goes out at once (SR bit 4), and the single-wire bus brings
    /// it back to the receiver (bit 5, the byte in DR) \[D: the UEM's MBUS pad is one line for both pins; the driver
    /// ignores what it receives while it sends, `0x012C90CC`'s state 7\].
    fn wr_mdr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[(MBUS_DR >> 1) as usize] = v as u16;
        if self.mbus_on() {
            self.reg[(MBUS_SR >> 1) as usize] |= mbus::SR_SENT | mbus::SR_RECEIVED;
        }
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
        let mbus = self.mbus_lines();
        let v = REGS.read(self, a, fx);
        self.mbus_follow(mbus, fx);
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
        let mbus = self.mbus_lines();
        REGS.write(self, a, value, fx);
        if let Owed::SetOut { bank, newv } = core::mem::take(&mut self.owed) {
            self.set_out(bank, newv, ports, fx);
        }
        ports.after_write(self, fx);
        self.mbus_follow(mbus, fx);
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

    /// A side-effect-free read of the latches and the status, unfiltered, a clear register 0 as on the bus; `accline`,
    /// where fitted, answers its registers.
    #[must_use]
    pub fn peek_with(&self, off: u32, accline: Option<&dyn AccLinePort>) -> u32 {
        if accline::is_reg(off)
            && let Some(l) = accline
        {
            return u32::from(l.read(off));
        }
        u32::from(match off {
            PSR1 => self.out[0],
            PSR2 => self.out[1],
            PSR3 => self.out[2],
            PCR1 | PCR2 | PCR3 => 0,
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
    slot(PCR1, "PUPGENIOPCR1", Rung::L1, Pup::rd_clr, Pup::wr_clr::<0>),
    slot(PSR2, "PUPGENIOPSR2", Rung::L1, Pup::rd_out::<1>, Pup::wr_set::<1>),
    slot(PCR2, "PUPGENIOPCR2", Rung::L1, Pup::rd_clr, Pup::wr_clr::<1>),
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
    slot(MBUS_CR1, "PUPMBUSUSARTCR1", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(MBUS_DR, "PUPMBUSUSARTDR", Rung::L0, Pup::rd_mdr, Pup::wr_mdr),
    slot(0x24, "PUPGENIOUSARTCR2", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x26, "PUPGENIOUSARTSR", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x28, "PUPGENIOUSARTCR1", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(0x2A, "PUPGENIOUSARTDR", Rung::L0, Pup::rd_latch, Pup::wr_latch),
    slot(PSR3, "PUPGENIOPSR3", Rung::L1, Pup::rd_out::<2>, Pup::wr_set::<2>),
    slot(PCR3, "PUPGENIOPCR3", Rung::L1, Pup::rd_clr, Pup::wr_clr::<2>),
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
