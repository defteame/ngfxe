// SPDX-License-Identifier: MPL-2.0

//! The UIF block at `0x06010400`: two 8-bit I/O ports with the keypad interrupt, the 9-bit LCD serial engine, the
//! camera port, and the CBUS master ([`cbus`], with its own table and section). State section `upp.uif`. Register names
//! are Nokia's (ESIM block map), the only ESIM facts the clean-room rule (CONTRIBUTING.md) admits.
//!
//! The LCD engine \[C\]: the firmware polls UIFUISTR bits 0 then 1 (up to 101 reads; a timeout drops the byte) before
//! it stores a command to UIFLCDCR or data to UIFLCDTDR, and polls bit 2 before it reads UIFCAMRDR. At L1 the engine
//! has no timing: bits 0 and 1 always read 1. The panel sits behind [`PanelLink`]; with none fitted a read-back gives
//! the fault-policy value.
//!
//! The ports and the keypad \[C\]: GenIO 34-39 are port 0 bits 0-5, 40-45 port 1 bits 0-5; the 5×5 keypad's columns are
//! port 0 bits 0-4 and its rows port 1 bits 0-4. A data register reads pin levels: an output reads its latch, an input
//! 1 (pulled up) unless a held key joins it to a driven-low line of the other port \[D, electrical\]. DDR/IMR/IER/PUCR
//! are set/clear pairs: the low byte sets, the high byte clears, clear wins \[D, from `hw_io_config` and the 04.08
//! scan\]. ISR latches a falling edge on an input whose IER bit is clear, and a new (ISR & IMR) bit raises
//! HW_KeyboardInt1 0x40D. A key off the matrix may ground one port line whatever the other port drives (the 3220's Left
//! on port 1 bit 5, its Right on port 0 bit 0 \[C:fw\]); those lines have their own section ([`LINES_SECTION`]), so
//! `upp.uif` is the same on every board.
//!
//! The camera port \[C\]: commands go to UIFCAMCR, bytes arrive in UIFCAMRDR (DMA peripheral 5), and the tick raises
//! HW_CameraTxInt 0x40B when the camera pulls TxDa low. The receiver shifts a byte in only when a consumer asks (the
//! DMA request poll or a data read, never a status poll) \[S\].
//!
//! The handlers reach the panel and the camera inside the access (`docs/architecture/machine.md#ports`): a handler
//! records what it owes, and [`Uif::read_with`] / [`Uif::write_with`] complete it right after the table returns. The
//! table, with its counting, stays the only dispatcher.

pub mod cbus;
pub mod codec;
pub mod wave;

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, NetId, ResetKind, Width};

use self::cbus::{CBAR, CBCCR, CBDLR, CBHDR, CBLDR, Cbus, CbusConfig, CbusError};

/// The block's base \[C\] (the firmware's access-control table; the CBUS driver's literal at `0x0134B528`).
pub const BASE: u32 = 0x0601_0400;
/// The block's window in bytes \[C\].
pub const SPAN: u32 = 0x42;
/// Halfword slots, `0x00..0x40`.
pub const NREGS: usize = ((SPAN + 1) >> 1) as usize;

/// `UIFP0DR`.
pub const P0DR: u32 = 0x00;
/// `UIFP0DDR`.
pub const P0DDR: u32 = 0x02;
/// `UIFP0IMR`.
pub const P0IMR: u32 = 0x04;
/// `UIFP0ISR`.
pub const P0ISR: u32 = 0x06;
/// `UIFP0IER`.
pub const P0IER: u32 = 0x08;
/// `UIFP0PUCR`.
pub const P0PUCR: u32 = 0x0A;
/// `UIFP1DR`.
pub const P1DR: u32 = 0x0C;
/// `UIFP1DDR`.
pub const P1DDR: u32 = 0x0E;
/// `UIFP1IMR`.
pub const P1IMR: u32 = 0x10;
/// `UIFP1ISR`.
pub const P1ISR: u32 = 0x12;
/// `UIFP1IER`.
pub const P1IER: u32 = 0x14;
/// `UIFP1PUCR`.
pub const P1PUCR: u32 = 0x16;
/// `UIFKDISER`.
pub const KDISER: u32 = 0x18;
/// `UIFLCDCR`: a command word (D/C = 0).
pub const LCDCR: u32 = 0x1A;
/// `UIFLCDTDR`: a data word (D/C = 1), the DMA destination of a screen refresh.
pub const LCDTDR: u32 = 0x1C;
/// `UIFCAMCR`: a command word to the camera.
pub const CAMCR: u32 = 0x1E;
/// `UIFCAMRDR`: the camera's byte, else the panel's read-back.
pub const CAMRDR: u32 = 0x28;
/// `UIFUISTR`: status.
pub const UISTR: u32 = 0x2A;
/// `UIFUICR`: control (a set/clear pair for the camera).
pub const UICR: u32 = 0x2C;
/// `UIFUISER`.
pub const UISER: u32 = 0x2E;
/// `UIFLCD2CR`.
pub const LCD2CR: u32 = 0x32;
/// `UIFLCD2TDR`.
pub const LCD2TDR: u32 = 0x34;
/// `UIFCTDB`.
pub const CTDB: u32 = 0x36;
/// `UIFCRDB`.
pub const CRDB: u32 = 0x38;
/// `UIFCRCR`.
pub const CRCR: u32 = 0x3A;
/// `UIFCSER`.
pub const CSER: u32 = 0x3C;
/// `UIFCSTR`.
pub const CSTR: u32 = 0x3E;

/// UIFUISTR bit 0: polled first before a write \[C\].
pub const UISTR_TX_READY0: u16 = 0x0001;
/// UIFUISTR bit 1: polled second.
pub const UISTR_TX_READY1: u16 = 0x0002;
/// UIFUISTR bit 2: a byte waits in UIFCAMRDR.
pub const UISTR_RX_READY: u16 = 0x0004;
/// UIFUICR bit 1 set: a camera transfer starts \[D\].
pub const UICR_CAM_XFER: u32 = 0x0002;
/// UIFUICR bit 1 cleared (0x0200): abandon it \[D\].
pub const UICR_CAM_ABORT: u32 = 0x0200;
/// Keypad columns (port 0 bits 0-4).
pub const KBD_COLS: usize = 5;
/// Keypad rows (port 1 bits 0-4): the UPP boards' matrix, the rows a block scans unless its node names more
/// ([`Uif::set_kbd_rows`]).
pub const KBD_ROWS: usize = 5;
/// The most keypad rows a node may name: port 1's eight lines, one bit each in a column's held keys.
pub const KBD_ROWS_MAX: usize = 8;
/// One 9-bit LCD word at ~6.5 MHz \[S\]: a full frame in ~34 ms, inside the firmware's 80 ms refresh timeout.
pub const LCD_BYTE_TICKS: u32 = 36;

/// The port line on GenIO pin `pin`: the port and the line's bit; `None` for a pin of the PUP's.
#[must_use]
pub const fn genio_line(pin: u32) -> Option<(u8, u8)> {
    match pin {
        34..=39 => Some((0, (pin - 34) as u8)),
        40..=45 => Some((1, (pin - 40) as u8)),
        _ => None,
    }
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section leaf (`upp.uif` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("uif", STATE_VERSION);
/// The held lines' section's version ([`UifLines`]).
pub const LINES_STATE_VERSION: u32 = 1;
/// The held lines' section leaf (`upp.uif.lines` on a one-node UPP board), registered only where a board's key grounds
/// a port line.
pub const LINES_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("uif", "lines", LINES_STATE_VERSION);

// --- the seams ---------------------------------------------------------------------------------------------------

/// The panel on the 9-bit link: a board device the UIF reaches from inside its register accesses.
pub trait PanelLink {
    /// One word: a command (`dc_data` false) or a data/parameter byte.
    fn write(&mut self, dc_data: bool, byte: u8, fx: &mut Effects);
    /// A read-back byte, consumed; `None` when the panel has nothing to say.
    fn read(&mut self, fx: &mut Effects) -> Option<u8>;
    /// Would a read return a byte? Side-effect free.
    fn peek(&self) -> Option<u8>;
}

/// The camera on the camera port; `ngfxe-part-camera`'s `CamHwa` methods map one-to-one. Times are node ticks.
pub trait CameraPort {
    /// A D/C = 0 word on RxDa: one byte the host wrote to UIFCAMCR.
    fn command(&mut self, now: u64, byte: u8);
    /// The host starts a transfer (UIFUICR bit 1 written).
    fn xfer_start(&mut self, now: u64);
    /// The host abandons the transfer in progress (UIFUICR bit 9 written).
    fn xfer_abort(&mut self, now: u64);
    /// The next TxDa word, if one is due at `now`: its byte and whether it ends an image (TxEnd).
    fn tx(&mut self, now: u64) -> Option<(u8, bool)>;
    /// Has the camera pulled TxDa low (an interrupt) by `now`? Consumes it: one falling edge, one answer.
    fn attention(&mut self, now: u64) -> bool;
    /// The earliest `now` at which `attention` may answer true or change anything; `u64::MAX` when nothing is pending,
    /// 0 to be asked every step. Side-effect free.
    fn attention_due(&self) -> u64;
    /// The earliest `now` at which `tx` may answer a byte; `u64::MAX` when none will come, 0 to leave it to the port's
    /// pacing. Side-effect free.
    fn tx_due(&self) -> u64;
}

/// No panel fitted.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NoPanel {}

impl PanelLink for NoPanel {
    fn write(&mut self, _: bool, _: u8, _: &mut Effects) {
        match *self {}
    }
    fn read(&mut self, _: &mut Effects) -> Option<u8> {
        match *self {}
    }
    fn peek(&self) -> Option<u8> {
        match *self {}
    }
}

/// No camera fitted.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NoCamera {}

impl CameraPort for NoCamera {
    fn command(&mut self, _: u64, _: u8) {
        match *self {}
    }
    fn xfer_start(&mut self, _: u64) {
        match *self {}
    }
    fn xfer_abort(&mut self, _: u64) {
        match *self {}
    }
    fn tx(&mut self, _: u64) -> Option<(u8, bool)> {
        match *self {}
    }
    fn attention(&mut self, _: u64) -> bool {
        match *self {}
    }
    fn attention_due(&self) -> u64 {
        match *self {}
    }
    fn tx_due(&self) -> u64 {
        match *self {}
    }
}

/// What a UIF access reaches beyond the block: the panel and the camera, when fitted (split borrows of the board's
/// devices).
#[derive(Debug)]
pub struct UifPorts<'a, L: ?Sized, C: ?Sized> {
    /// The panel on the 9-bit link.
    pub lcd: Option<&'a mut L>,
    /// The camera on the camera port.
    pub cam: Option<&'a mut C>,
}

impl UifPorts<'_, NoPanel, NoCamera> {
    /// Nothing fitted.
    #[must_use]
    pub const fn none() -> Self {
        UifPorts { lcd: None, cam: None }
    }
}

// --- the model ---------------------------------------------------------------------------------------------------

/// One GenIO port.
#[derive(ngfxe_emu_state::Visit, Copy, Clone, Debug, Default, PartialEq, Eq)]
#[schema(prefix = "p->")]
pub struct UifPort {
    /// The output latch.
    #[state]
    pub dr: u8,
    /// DDR's state (low-byte form): a bit set = output \[D\].
    #[state]
    pub ddr: u8,
    /// IMR's state.
    #[state]
    pub imr: u8,
    /// IER's state.
    #[state]
    pub ier: u8,
    /// PUCR's state.
    #[state]
    pub pucr: u8,
    /// The falling-edge latch.
    #[state]
    pub isr: u8,
    /// Pin levels at the last evaluation.
    #[state]
    pub level: u8,
}

/// The lines whose latches the keyboard's acknowledge clears in each port: the matrix's 0–4, unless the node names
/// others ([`Uif::set_ack_lines`]).
pub const KBD_ACK_LINES: u8 = 0x1F;

/// The port lines a board's keys ground: bit *n* of `held[p]`, line *n* of port *p* held low by a key.
#[derive(ngfxe_emu_state::Visit, Copy, Clone, Debug, Default, PartialEq, Eq)]
#[schema(prefix = "l->")]
pub struct UifLines {
    /// The lines held low, port by port.
    #[state]
    pub held: [u8; 2],
    /// Presses and releases on a line.
    #[state]
    pub n_events: u64,
}

/// How the node builds the block; its nets are the node's wiring (`ngfxe_node_upp::wiring::uif` on the UPP8M).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UifConfig {
    /// The CBUS master inside it.
    pub cbus: CbusConfig,
    /// The keypad's interrupt net (the UPP8M's `HW_KeyboardInt1`, `0x40D`: CTSI group 2 bit 2 \[C\]).
    pub kbd_irq: NetId,
    /// The camera's interrupt net (the UPP8M's `HW_CameraTxInt`, `0x40B` \[C\]).
    pub cam_irq: NetId,
}

/// What a handler owes the ports once the table has returned.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
enum Owed {
    #[default]
    Nothing,
    /// A word onto the link: the last step of `wr_lcdcr`/`wr_lcdtdr`.
    LcdWrite { dc: bool, byte: u8 },
    /// UIFCAMRDR's value: `rd_camrdr` after the latch-free part.
    CamRdr,
    /// UIFUISTR's value (its bit 2 asks the panel).
    Uistr,
    /// A camera command: the last step of `wr_camcr`.
    CamCmd(u8),
    /// UIFUICR's camera actions: `wr_uicr` after the latch.
    Uicr(u32),
}

/// The UIF block, with its CBUS master (a separate section).
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "u->")]
pub struct Uif {
    /// The CBUS master behind `+0x20..+0x26` and `+0x30` (section `upp.cbus`).
    #[skip(wiring)]
    pub cbus: Cbus,
    /// The port lines keys ground, where a board has such a key ([`Uif::attach_lines`]). Whether they exist is wiring;
    /// what they hold is in [`LINES_SECTION`], never this section.
    #[skip(wiring)]
    lines: Option<UifLines>,
    /// Port by port, the lines where a set IER bit latches the line's rise rather than no edge
    /// ([`Uif::latch_rises_on_ier`]): wiring, never state.
    #[skip(wiring)]
    rises_on_ier: [u8; 2],
    /// Port by port, the lines whose latches the keyboard's acknowledge clears ([`Uif::set_ack_lines`]): wiring, never
    /// state.
    #[skip(wiring)]
    ack_lines: [u8; 2],
    /// The keypad's rows, port 1's lines from 0 ([`KBD_ROWS`] unless [`Uif::set_kbd_rows`] names more): wiring, never
    /// state.
    #[skip(wiring)]
    kbd_rows: usize,
    /// The latched value of every owned register, indexed `off >> 1`.
    #[state]
    pub reg: [u16; NREGS],
    /// The two GenIO ports.
    #[state]
    pub port: [UifPort; 2],
    /// Bit r of `keys[c]`: key (c, r) held.
    #[state]
    pub keys: [u8; KBD_COLS],
    /// ISR & IMR at the last evaluation.
    #[state]
    pub irq_seen: [u8; 2],
    /// Bit r of `unseen[c]`: key (c, r) held and no port read has shown it down yet. Report only.
    #[state]
    pub unseen: [u8; KBD_COLS],
    /// The LCD transmitter's byte period.
    #[fact("the LCD byte period")]
    pub byte_ticks: u32,
    /// A DMA request pulse is pending ...
    #[state]
    pub pulse_pending: bool,
    /// ... at this tick.
    #[state]
    pub pulse_at: u64,
    /// The link observer: when the transmitter accepted its last word.
    #[state]
    pub tx_prev_at: u64,
    /// Any word yet.
    #[state]
    pub tx_any: bool,
    /// The last word was a DMA unit.
    #[state]
    pub tx_last_dma: bool,
    /// CPU words.
    #[state]
    pub n_tx_cpu: u64,
    /// CPU words less than a word-time after the previous word.
    #[state]
    pub n_tx_early: u64,
    /// ... of which after a DMA word.
    #[state]
    pub n_tx_early_dma: u64,
    /// The closest a CPU word followed a word.
    #[state]
    pub tx_gap_min: u64,
    /// A camera byte waits in UIFCAMRDR ...
    #[state]
    pub cam_have: bool,
    /// ... this one.
    #[state]
    pub cam_byte: u8,
    /// The next byte may be shifted in from here.
    #[state]
    pub cam_next_at: u64,
    /// LCD command words.
    #[state]
    pub n_lcd_cmd: u64,
    /// LCD data words.
    #[state]
    pub n_lcd_data: u64,
    /// ... by DMA.
    #[state]
    pub n_lcd_data_dma: u64,
    /// UIFCAMRDR reads that went to the panel.
    #[state]
    pub n_lcd_read: u64,
    /// ... that found nothing.
    #[state]
    pub n_lcd_read_empty: u64,
    /// Second-display words (none fitted).
    #[state]
    pub n_lcd2_write: u64,
    /// UIFUISTR writes (meaning \[U\]).
    #[state]
    pub n_uistr_write: u64,
    /// 0x40D raised.
    #[state]
    pub n_kbd_irq: u64,
    /// Keyboard acks.
    #[state]
    pub n_kbd_acks: u64,
    /// ISR writes (ignored).
    #[state]
    pub n_isr_writes: u64,
    /// Key presses and releases.
    #[state]
    pub n_key_events: u64,
    /// LCD DMA request pulses taken.
    #[state]
    pub n_dreq_taken: u64,
    /// Camera commands.
    #[state]
    pub n_cam_cmd: u64,
    /// Camera bytes shifted in.
    #[state]
    pub n_cam_rx: u64,
    /// ... with TxEnd.
    #[state]
    pub n_cam_rx_end: u64,
    /// 0x40B raised.
    #[state]
    pub n_cam_irq: u64,
    /// Camera DMA requests answered.
    #[state]
    pub n_cam_dreq: u64,
    /// Camera transfers started.
    #[state]
    pub n_cam_xfer: u64,
    /// Camera transfers abandoned.
    #[state]
    pub n_cam_abort: u64,
    /// Presses a port read showed down while held.
    #[state]
    pub n_keys_seen: u64,
    /// Presses released before any read did.
    #[state]
    pub n_keys_missed: u64,
    #[skip(wiring)]
    kbd_irq: NetId,
    #[skip(wiring)]
    cam_irq: NetId,
    #[skip(transient)]
    owed: Owed,
}

/// The state in the low byte, its complement in the high.
const fn pair_read(st: u8) -> u32 {
    st as u32 | ((!st as u32) & 0xFF) << 8
}

/// The low byte sets, the high byte clears, clear wins.
const fn pair_write(st: u8, v: u32) -> u8 {
    (st | (v as u8)) & !((v >> 8) as u8)
}

impl Uif {
    /// A fresh block: every latch zero but both ports' IER and PUCR (all set), the pin levels evaluated; the CBUS
    /// master fresh ([`Cbus::new`]).
    ///
    /// # Errors
    ///
    /// The CBUS master's refusal of a zero bit period.
    pub fn new(cfg: &UifConfig) -> Result<Uif, CbusError> {
        let mut u = Uif {
            cbus: Cbus::new(&cfg.cbus)?,
            lines: None,
            rises_on_ier: [0; 2],
            ack_lines: [KBD_ACK_LINES; 2],
            kbd_rows: KBD_ROWS,
            reg: [0; NREGS],
            port: [UifPort::default(); 2],
            keys: [0; KBD_COLS],
            irq_seen: [0; 2],
            unseen: [0; KBD_COLS],
            byte_ticks: LCD_BYTE_TICKS,
            pulse_pending: false,
            pulse_at: 0,
            tx_prev_at: 0,
            tx_any: false,
            tx_last_dma: false,
            n_tx_cpu: 0,
            n_tx_early: 0,
            n_tx_early_dma: 0,
            tx_gap_min: u64::MAX,
            cam_have: false,
            cam_byte: 0,
            cam_next_at: 0,
            n_lcd_cmd: 0,
            n_lcd_data: 0,
            n_lcd_data_dma: 0,
            n_lcd_read: 0,
            n_lcd_read_empty: 0,
            n_lcd2_write: 0,
            n_uistr_write: 0,
            n_kbd_irq: 0,
            n_kbd_acks: 0,
            n_isr_writes: 0,
            n_key_events: 0,
            n_dreq_taken: 0,
            n_cam_cmd: 0,
            n_cam_rx: 0,
            n_cam_rx_end: 0,
            n_cam_irq: 0,
            n_cam_dreq: 0,
            n_cam_xfer: 0,
            n_cam_abort: 0,
            n_keys_seen: 0,
            n_keys_missed: 0,
            kbd_irq: cfg.kbd_irq,
            cam_irq: cfg.cam_irq,
            owed: Owed::Nothing,
        };
        for pn in 0..2 {
            u.port[pn].ier = 0xFF;
            u.port[pn].pucr = 0xFF;
            u.port[pn].level = u.port_levels(pn);
        }
        Ok(u)
    }

    /// The node's `now` at the access.
    fn now(&self, a: &Access) -> u64 {
        crate::clock::ticks(a.time)
    }

    // --- the two I/O ports and the keypad matrix -----------------------------------------------------------------

    /// Is `line` of port `p` driven low (an output whose latch is 0)?
    const fn driven_low(p: &UifPort, line: usize) -> bool {
        (p.ddr >> line) & 1 != 0 && (p.dr >> line) & 1 == 0
    }

    /// Every line of port `pn` from its latch, its direction and the held keys. A key joins one column to one row;
    /// ghosting through two held keys is not followed \[S\]. A key on one line holds that input low (an output reads
    /// its latch \[S\]).
    fn port_levels(&self, pn: usize) -> u8 {
        let p = &self.port[pn];
        let q = &self.port[pn ^ 1];
        let grounded = self.lines.map_or(0, |l| l.held[pn]);
        let mut lv = 0u8;
        for n in 0..8usize {
            let bit = if (p.ddr >> n) & 1 != 0 {
                (p.dr >> n) & 1
            } else {
                let mut bit = 1u8;
                if pn == 0 && n < KBD_COLS {
                    for r in 0..self.kbd_rows {
                        if (self.keys[n] >> r) & 1 != 0 && Self::driven_low(q, r) {
                            bit = 0;
                        }
                    }
                } else if pn == 1 && n < self.kbd_rows {
                    for c in 0..KBD_COLS {
                        if (self.keys[c] >> n) & 1 != 0 && Self::driven_low(q, c) {
                            bit = 0;
                        }
                    }
                }
                if (grounded >> n) & 1 != 0 {
                    bit = 0;
                }
                bit
            };
            lv |= bit << n;
        }
        lv
    }

    /// A port read that showed a held key down has seen it (report only).
    fn kbd_note_seen(&mut self, pn: usize, lv: u8) {
        for c in 0..KBD_COLS {
            for r in 0..self.kbd_rows {
                let (here, there) = if pn == 0 { (c, r) } else { (r, c) };
                let p = self.port[pn];
                let q = self.port[pn ^ 1];
                if (self.unseen[c] >> r) & 1 == 0
                    || (p.ddr >> here) & 1 != 0
                    || (lv >> here) & 1 != 0
                    || !Self::driven_low(&q, there)
                {
                    continue;
                }
                self.unseen[c] &= !(1u8 << r);
                self.n_keys_seen += 1;
            }
        }
    }

    fn port_read(&mut self, pn: usize) -> u8 {
        let lv = self.port_levels(pn);
        self.kbd_note_seen(pn, lv);
        lv
    }

    /// Recomputes both ports' levels, latches falling edges on inputs whose IER bit is clear (and rising edges where it
    /// is set, on the lines of [`Uif::latch_rises_on_ier`]), and raises 0x40D on a new (ISR & IMR) bit (deferred inside
    /// a callback, at once outside).
    fn kbd_eval(&mut self, fx: &mut Effects) {
        let mut raise = false;
        for pn in 0..2 {
            let rises = self.rises_on_ier[pn];
            let now = self.port_levels(pn);
            let p = &mut self.port[pn];
            let edge = (p.level & !now & !p.ier) | (!p.level & now & p.ier & rises);
            let latched = edge & !p.ddr;
            p.level = now;
            p.isr |= latched;
            let cur = p.isr & p.imr;
            if cur & !self.irq_seen[pn] != 0 {
                raise = true;
            }
            self.irq_seen[pn] = cur;
        }
        if raise {
            self.n_kbd_irq += 1;
            fx.raise(self.kbd_irq);
        }
    }

    fn rd_dr(&mut self, pn: usize) -> u32 {
        u32::from(self.port_read(pn))
    }

    fn wr_dr(&mut self, pn: usize, v: u32, fx: &mut Effects) {
        self.port[pn].dr = v as u8;
        self.kbd_eval(fx);
    }

    fn rd_p0dr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.rd_dr(0)
    }
    fn wr_p0dr(&mut self, _: &Access, fx: &mut Effects, v: u32) {
        self.wr_dr(0, v, fx);
    }
    fn rd_p1dr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.rd_dr(1)
    }
    fn wr_p1dr(&mut self, _: &Access, fx: &mut Effects, v: u32) {
        self.wr_dr(1, v, fx);
    }

    fn rd_p0isr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.port[0].isr)
    }
    fn rd_p1isr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.port[1].isr)
    }
    /// An ISR write is ignored and counted.
    fn wr_isr(&mut self, _: &Access, _: &mut Effects, _: u32) {
        self.n_isr_writes += 1;
    }

    // --- the 9-bit LCD engine --------------------------------------------------------------------------------------

    /// One word onto the link, as the observer sees it. Changes nothing the guest can read.
    fn tx_note(&mut self, now: u64, dma: bool) {
        if !dma {
            self.n_tx_cpu += 1;
            if self.tx_any {
                let gap = now.wrapping_sub(self.tx_prev_at);
                if gap < self.tx_gap_min {
                    self.tx_gap_min = gap;
                }
                if gap < u64::from(self.byte_ticks) {
                    self.n_tx_early += 1;
                    if self.tx_last_dma {
                        self.n_tx_early_dma += 1;
                    }
                }
            }
        }
        self.tx_prev_at = now;
        self.tx_any = true;
        self.tx_last_dma = dma;
    }

    /// UIFLCDCR: one command word (D/C = 0), selected by the offset, not by a bit of the value \[C\].
    fn wr_lcdcr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let now = self.now(a);
        self.tx_note(now, a.is_dma());
        self.reg[(LCDCR >> 1) as usize] = v as u16;
        self.n_lcd_cmd += 1;
        self.owed = Owed::LcdWrite {
            dc: false,
            byte: v as u8,
        };
    }

    /// UIFLCDTDR: one data word (D/C = 1). A byte-time later the transmitter pulses its DMA request, whether the CPU or
    /// DMA wrote it \[D\]; `lcd_dma_write` primes the first byte by hand after starting the channel \[C\].
    fn wr_lcdtdr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let now = self.now(a);
        let dma = a.is_dma();
        self.tx_note(now, dma);
        self.reg[(LCDTDR >> 1) as usize] = v as u16;
        self.n_lcd_data += 1;
        if dma {
            self.n_lcd_data_dma += 1;
        }
        self.pulse_pending = true;
        self.pulse_at = now.wrapping_add(u64::from(self.byte_ticks));
        self.owed = Owed::LcdWrite {
            dc: true,
            byte: v as u8,
        };
    }

    /// UIFCAMRDR: the value is the ports' (the camera's byte, else the panel's read-back).
    fn rd_camrdr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.owed = Owed::CamRdr;
        0
    }

    /// UIFUISTR: the value asks the panel (bit 2).
    fn rd_uistr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.owed = Owed::Uistr;
        0
    }

    fn wr_uistr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[(UISTR >> 1) as usize] = v as u16;
        self.n_uistr_write += 1;
    }

    /// UIFCAMCR: one command word to the camera (D/C = 0, its own chip select).
    fn wr_camcr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let now = self.now(a);
        self.tx_note(now, a.is_dma());
        self.reg[(CAMCR >> 1) as usize] = v as u16;
        self.n_cam_cmd += 1;
        self.owed = Owed::CamCmd(v as u8);
    }

    /// UIFUICR: latched as written; the camera actions follow.
    fn wr_uicr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.reg[(UICR >> 1) as usize] = v as u16;
        self.owed = Owed::Uicr(v);
    }

    /// The second display's engine: none fitted, the words counted and latched.
    fn wr_lcd2cr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.n_lcd2_write += 1;
        self.reg[(LCD2CR >> 1) as usize] = v as u16;
    }

    fn wr_lcd2tdr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.n_lcd2_write += 1;
        self.reg[(LCD2TDR >> 1) as usize] = v as u16;
    }

    /// Shift one byte in from TxDa if one is due and the holding register is free (demand-driven).
    fn cam_pull<C: CameraPort + ?Sized>(&mut self, now: u64, cam: Option<&mut C>) {
        let Some(cam) = cam else { return };
        if self.cam_have || now < self.cam_next_at {
            return;
        }
        let Some((b, end)) = cam.tx(now) else { return };
        self.cam_have = true;
        self.cam_byte = b;
        self.n_cam_rx += 1;
        if end {
            self.n_cam_rx_end += 1;
        }
    }

    /// The holding register empties; the first byte takes a byte-time.
    fn cam_flush(&mut self, now: u64) {
        self.cam_have = false;
        self.cam_next_at = now.wrapping_add(u64::from(self.byte_ticks));
    }

    /// UIFUISTR: bits 0/1 always; bit 2 while the camera's or the panel's byte waits.
    fn uistr_value<L: PanelLink + ?Sized>(&self, lcd: Option<&L>) -> u32 {
        let mut v = u32::from(UISTR_TX_READY0 | UISTR_TX_READY1);
        if self.cam_have || lcd.is_some_and(|l| l.peek().is_some()) {
            v |= u32::from(UISTR_RX_READY);
        }
        v
    }

    /// A read with the panel and the camera wired (the machine's path).
    pub fn read_with<L: PanelLink + ?Sized, C: CameraPort + ?Sized>(
        &mut self,
        a: &Access,
        fx: &mut Effects,
        ports: &mut UifPorts<'_, L, C>,
    ) -> u32 {
        if is_cbus(a.off) {
            return cbus::REGS.read(&mut self.cbus, a, fx);
        }
        self.owed = Owed::Nothing;
        let v = REGS.read(self, a, fx);
        match core::mem::take(&mut self.owed) {
            Owed::CamRdr => {
                let now = self.now(a);
                self.cam_pull(now, ports.cam.as_deref_mut());
                if self.cam_have {
                    self.cam_have = false;
                    self.cam_next_at = now.wrapping_add(u64::from(self.byte_ticks));
                    return u32::from(self.cam_byte);
                }
                self.n_lcd_read += 1;
                match ports.lcd.as_deref_mut().and_then(|l| l.read(fx)) {
                    Some(b) => u32::from(b),
                    None => {
                        self.n_lcd_read_empty += 1;
                        fx.fault_value(2)
                    }
                }
            }
            Owed::Uistr => self.uistr_value(ports.lcd.as_deref()),
            _ => v,
        }
    }

    /// A write with the panel and the camera wired.
    pub fn write_with<L: PanelLink + ?Sized, C: CameraPort + ?Sized>(
        &mut self,
        a: &Access,
        value: u32,
        fx: &mut Effects,
        ports: &mut UifPorts<'_, L, C>,
    ) {
        if is_cbus(a.off) {
            cbus::REGS.write(&mut self.cbus, a, value, fx);
            return;
        }
        self.owed = Owed::Nothing;
        REGS.write(self, a, value, fx);
        match core::mem::take(&mut self.owed) {
            Owed::LcdWrite { dc, byte } => {
                if let Some(l) = ports.lcd.as_deref_mut() {
                    l.write(dc, byte, fx);
                }
            }
            Owed::CamCmd(byte) => {
                if let Some(c) = ports.cam.as_deref_mut() {
                    c.command(self.now(a), byte);
                }
            }
            Owed::Uicr(v) => {
                let now = self.now(a);
                let Some(c) = ports.cam.as_deref_mut() else { return };
                if v & UICR_CAM_ABORT != 0 {
                    self.n_cam_abort += 1;
                    self.cam_flush(now);
                    c.xfer_abort(now);
                }
                if v & UICR_CAM_XFER != 0 {
                    self.n_cam_xfer += 1;
                    self.cam_flush(now);
                    c.xfer_start(now);
                }
            }
            _ => {}
        }
    }

    /// A register's value, with the panel for UIFUISTR's bit 2: side-effect free.
    #[must_use]
    pub fn peek_with<L: PanelLink + ?Sized>(&self, off: u32, lcd: Option<&L>) -> u32 {
        if is_cbus(off) {
            return self.cbus.peek_reg(off);
        }
        match off {
            UISTR => self.uistr_value(lcd),
            P0DR => u32::from(self.port_levels(0)),
            P1DR => u32::from(self.port_levels(1)),
            CAMRDR => 0,
            _ if ((off >> 1) as usize) < NREGS => u32::from(self.reg[(off >> 1) as usize]),
            _ => 0,
        }
    }

    /// A reset: the CBUS master first (its barrier cancelled), then the latches to zero, the port pair registers to
    /// ESIM's reset words \[S\] (IER and PUCR set), the pulse, the observer's link state and the camera holding
    /// register. The held keys, `unseen` and the counters stay.
    pub fn reset_with(&mut self, cx: &mut Ctx) {
        self.cbus.reset_with(cx);
        self.reg = [0; NREGS];
        for pn in 0..2 {
            self.port[pn] = UifPort {
                ier: 0xFF,
                pucr: 0xFF,
                ..UifPort::default()
            };
            self.port[pn].level = self.port_levels(pn);
        }
        self.irq_seen = [0; 2];
        self.pulse_pending = false;
        self.tx_any = false;
        self.tx_last_dma = false;
        self.cam_have = false;
        self.cam_next_at = 0;
    }

    /// A camera fitted or removed: the holding register empties.
    pub const fn attach_cam(&mut self) {
        self.cam_have = false;
    }

    /// Once per device phase, outside any callback: raises HW_CameraTxInt when the camera pulls TxDa low. Nothing
    /// without a camera.
    pub fn tick<C: CameraPort + ?Sized>(&mut self, fx: &mut Effects, now: u64, cam: Option<&mut C>) {
        let Some(cam) = cam else { return };
        if cam.attention(now) {
            self.n_cam_irq += 1;
            fx.raise(self.cam_irq);
        }
    }

    /// When [`Uif::tick`] may do anything: the camera's answer, never without one.
    #[must_use]
    pub fn tick_due<C: CameraPort + ?Sized>(&self, cam: Option<&C>) -> u64 {
        cam.map_or(u64::MAX, CameraPort::attention_due)
    }

    /// The camera receiver's DMA request (peripheral 5, UIFCAMRDR): true while a camera byte waits, after shifting one
    /// in if one is due.
    pub fn cam_dreq_take<C: CameraPort + ?Sized>(&mut self, now: u64, cam: Option<&mut C>) -> bool {
        self.cam_pull(now, cam);
        if self.cam_have {
            self.n_cam_dreq += 1;
        }
        self.cam_have
    }

    /// When [`Uif::cam_dreq_take`] may answer true or shift a byte in.
    #[must_use]
    pub fn cam_dreq_due<C: CameraPort + ?Sized>(&self, cam: Option<&C>) -> u64 {
        if self.cam_have {
            return 0;
        }
        cam.map_or(u64::MAX, |c| c.tx_due().max(self.cam_next_at))
    }

    /// Press or release keypad position (column, row) in firmware coordinates: the pins are re-evaluated, so a press
    /// can raise 0x40D. Called outside any device callback (the runner).
    pub fn key(&mut self, fx: &mut Effects, col: u32, row: u32, down: bool) {
        if col as usize >= KBD_COLS || row as usize >= self.kbd_rows {
            return;
        }
        let (c, m) = (col as usize, 1u8 << row);
        let was = self.keys[c];
        self.keys[c] = if down { was | m } else { was & !m };
        if self.keys[c] != was {
            self.n_key_events += 1;
            if down {
                self.unseen[c] |= m;
            } else if self.unseen[c] & m != 0 {
                self.unseen[c] &= !m;
                self.n_keys_missed += 1;
            }
        }
        self.kbd_eval(fx);
    }

    /// Gives the block the port lines keys ground ([`UifLines`]). The node calls it before the first step on a board
    /// with a key on a port line; a second call keeps what the first gave.
    pub fn attach_lines(&mut self) {
        if self.lines.is_none() {
            self.lines = Some(UifLines::default());
        }
    }

    /// Makes a set IER bit select the rising edge of `lines` (port 0's, port 1's), so ISR latches a key's release where
    /// it would otherwise latch no edge. The node calls it before the first step for a die whose keyboard handler sets
    /// a key's IER bit once it has seen the press and clears it at the release.
    pub const fn latch_rises_on_ier(&mut self, lines: [u8; 2]) {
        self.rises_on_ier = lines;
    }

    /// Names the lines whose latches the keyboard's acknowledge clears (port 0's, port 1's) in place of
    /// [`KBD_ACK_LINES`]. The node calls it before the first step on a board with keys past the matrix's lines.
    pub const fn set_ack_lines(&mut self, lines: [u8; 2]) {
        self.ack_lines = lines;
    }

    /// Makes the keypad's matrix `rows` rows, port 1's lines 0 to `rows - 1`, in place of [`KBD_ROWS`]; past
    /// [`KBD_ROWS_MAX`] it keeps the most. The node calls it before the first step for a die whose keypad scans more
    /// rows (the 7610's six). The rows are wiring: no section changes.
    pub const fn set_kbd_rows(&mut self, rows: usize) {
        self.kbd_rows = if rows > KBD_ROWS_MAX { KBD_ROWS_MAX } else { rows };
    }

    /// The keypad's rows ([`Uif::set_kbd_rows`]).
    #[must_use]
    pub const fn kbd_rows(&self) -> usize {
        self.kbd_rows
    }

    /// The port lines keys ground, where the block has them.
    #[must_use]
    pub const fn lines(&self) -> Option<&UifLines> {
        self.lines.as_ref()
    }

    /// The same, mutable, for the node's section visit.
    pub const fn lines_mut(&mut self) -> Option<&mut UifLines> {
        self.lines.as_mut()
    }

    /// How the chip drives line `bit` of port `port`: `Some(latch)` while its direction makes it an output, `None`
    /// while it is an input, or past the ports.
    #[must_use]
    pub const fn driven(&self, port: u32, bit: u32) -> Option<bool> {
        if port > 1 || bit > 7 {
            return None;
        }
        let p = &self.port[port as usize];
        if (p.ddr >> bit) & 1 != 0 {
            Some((p.dr >> bit) & 1 != 0)
        } else {
            None
        }
    }

    /// Whether the chip's own pull-up is on at line `bit` of port `port` (PUCR), which holds the line high while nothing
    /// drives it; false past the ports.
    #[must_use]
    pub const fn pulled_up(&self, port: u32, bit: u32) -> bool {
        port <= 1 && bit <= 7 && (self.port[port as usize].pucr >> bit) & 1 != 0
    }

    /// Press or release the key that grounds line `bit` of port `port`: the pins are re-evaluated, so a press can raise
    /// 0x40D. Called outside any device callback (the runner). Does nothing on a block without the lines
    /// ([`Uif::attach_lines`]) or past the ports.
    pub fn ground(&mut self, fx: &mut Effects, port: u32, bit: u32, down: bool) {
        let Some(l) = self.lines.as_mut() else {
            return;
        };
        if port > 1 || bit > 7 {
            return;
        }
        let (h, m) = (&mut l.held[port as usize], 1u8 << bit);
        let was = *h;
        *h = if down { was | m } else { was & !m };
        if *h != was {
            l.n_events = l.n_events.wrapping_add(1);
        }
        self.kbd_eval(fx);
    }

    /// The keyboard interrupt was acknowledged (CTSIIIDR3 bit 2, the CTSI's acknowledge port): both edge latches clear
    /// their matrix lines 0–4, or the lines named by [`Uif::set_ack_lines`] (ESIM's coupling \[S\]). Without it a stale
    /// latch re-raises as soon as the handler restores the masks.
    pub fn kbd_ack(&mut self) {
        self.n_kbd_acks += 1;
        for pn in 0..2 {
            self.port[pn].isr &= !self.ack_lines[pn];
            self.irq_seen[pn] = self.port[pn].isr & self.port[pn].imr;
        }
    }

    /// The LCD transmitter's DMA request: true, and consumed, when a pulse newer than `since` is due at `now`.
    pub const fn lcd_dreq_take(&mut self, since: u64, now: u64) -> bool {
        if !self.pulse_pending || self.pulse_at <= since || now < self.pulse_at {
            return false;
        }
        self.pulse_pending = false;
        self.n_dreq_taken += 1;
        true
    }

    /// When [`Uif::lcd_dreq_take`]`(since)` may answer true.
    #[must_use]
    pub const fn lcd_dreq_due(&self, since: u64) -> u64 {
        if self.pulse_pending && self.pulse_at > since {
            self.pulse_at
        } else {
            u64::MAX
        }
    }

    /// The block's report lines (`uif …`). `lcd` and `cam` are the fitted parts' names, `None` when nothing is fitted.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write, lcd: Option<&str>, cam: Option<&str>) -> core::fmt::Result {
        writeln!(
            f,
            "uif       lcd {}: cmd={} data={} (dma {}) read={} (empty {}) lcd2={} uistr-writes={}",
            lcd.unwrap_or("none fitted"),
            self.n_lcd_cmd,
            self.n_lcd_data,
            self.n_lcd_data_dma,
            self.n_lcd_read,
            self.n_lcd_read_empty,
            self.n_lcd2_write,
            self.n_uistr_write
        )?;
        let (p0, p1) = (&self.port[0], &self.port[1]);
        writeln!(
            f,
            "uif       ports P0 dr={:02X} ddr={:02X} imr={:02X} lv={:02X}  P1 dr={:02X} ddr={:02X} imr={:02X} lv={:02X}  \
             UICR=0x{:04X} UISER=0x{:04X}",
            p0.dr,
            p0.ddr,
            p0.imr,
            p0.level,
            p1.dr,
            p1.ddr,
            p1.imr,
            p1.level,
            self.reg[(UICR >> 1) as usize],
            self.reg[(UISER >> 1) as usize]
        )?;
        writeln!(
            f,
            "uif       keypad key-events={} irq-0x40D={} acks={} isr-writes={}  dma-requests={}",
            self.n_key_events, self.n_kbd_irq, self.n_kbd_acks, self.n_isr_writes, self.n_dreq_taken
        )?;
        if cam.is_some() || self.n_cam_cmd != 0 {
            writeln!(
                f,
                "uif       camera {}: commands={} transfers={} aborts={} rx={} (TxEnd {}) dma={} irq-0x40B={}",
                cam.unwrap_or("none fitted"),
                self.n_cam_cmd,
                self.n_cam_xfer,
                self.n_cam_abort,
                self.n_cam_rx,
                self.n_cam_rx_end,
                self.n_cam_dreq,
                self.n_cam_irq
            )?;
        }
        writeln!(
            f,
            "uif       keys seen={} missed={}",
            self.n_keys_seen, self.n_keys_missed
        )?;
        let closest: i64 = if self.tx_gap_min == u64::MAX {
            -1
        } else {
            self.tx_gap_min as i64
        };
        writeln!(
            f,
            "uif       link cpu-words={} early={} (behind a DMA word {}) closest={} ticks, {} ticks a word",
            self.n_tx_cpu, self.n_tx_early, self.n_tx_early_dma, closest, self.byte_ticks
        )
    }
}

macro_rules! port_pairs {
    ($($rd:ident, $wr:ident, $pn:expr, $field:ident;)*) => {
        impl Uif {$(
            fn $rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
                pair_read(self.port[$pn].$field)
            }
            fn $wr(&mut self, _: &Access, fx: &mut Effects, v: u32) {
                self.port[$pn].$field = pair_write(self.port[$pn].$field, v);
                self.kbd_eval(fx);
            }
        )*}
    };
}

port_pairs! {
    rd_p0ddr, wr_p0ddr, 0, ddr;
    rd_p0imr, wr_p0imr, 0, imr;
    rd_p0ier, wr_p0ier, 0, ier;
    rd_p0pucr, wr_p0pucr, 0, pucr;
    rd_p1ddr, wr_p1ddr, 1, ddr;
    rd_p1imr, wr_p1imr, 1, imr;
    rd_p1ier, wr_p1ier, 1, ier;
    rd_p1pucr, wr_p1pucr, 1, pucr;
}

impl Uif {
    /// A latch's read (the plain latches, and the registers whose write has an effect): the register at the access's
    /// offset.
    fn rd_latch(&mut self, a: &Access, _: &mut Effects) -> u32 {
        u32::from(self.reg[(a.off >> 1) as usize])
    }

    /// A plain latch's write: into the register at the access's offset.
    fn wr_latch(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.reg[(a.off >> 1) as usize] = v as u16;
    }
}

/// The five offsets the CBUS master's table answers.
const fn is_cbus(off: u32) -> bool {
    matches!(off, CBDLR | CBAR | CBHDR | CBLDR | CBCCR)
}

regs! {
    /// The table: every offset in the block but the CBUS master's. `+0x40`, in Nokia's map with no name, stays absent
    /// for the discovery hook.
    pub const REGS: RegTable<Uif> = "uif" {
        0x00 UIFP0DR    L1 off rw(Uif::rd_p0dr, Uif::wr_p0dr);
        0x02 UIFP0DDR   L1 off rw(Uif::rd_p0ddr, Uif::wr_p0ddr);
        0x04 UIFP0IMR   L1 off rw(Uif::rd_p0imr, Uif::wr_p0imr);
        0x06 UIFP0ISR   L1 off rw(Uif::rd_p0isr, Uif::wr_isr);
        0x08 UIFP0IER   L1 off rw(Uif::rd_p0ier, Uif::wr_p0ier);
        0x0A UIFP0PUCR  L1 off rw(Uif::rd_p0pucr, Uif::wr_p0pucr);
        0x0C UIFP1DR    L1 off rw(Uif::rd_p1dr, Uif::wr_p1dr);
        0x0E UIFP1DDR   L1 off rw(Uif::rd_p1ddr, Uif::wr_p1ddr);
        0x10 UIFP1IMR   L1 off rw(Uif::rd_p1imr, Uif::wr_p1imr);
        0x12 UIFP1ISR   L1 off rw(Uif::rd_p1isr, Uif::wr_isr);
        0x14 UIFP1IER   L1 off rw(Uif::rd_p1ier, Uif::wr_p1ier);
        0x16 UIFP1PUCR  L1 off rw(Uif::rd_p1pucr, Uif::wr_p1pucr);
        0x18 UIFKDISER  L0 off rw(Uif::rd_latch, Uif::wr_latch);
        0x1A UIFLCDCR   L1 off rw(Uif::rd_latch, Uif::wr_lcdcr);
        0x1C UIFLCDTDR  L1 off rw(Uif::rd_latch, Uif::wr_lcdtdr);
        0x1E UIFCAMCR   L1 off rw(Uif::rd_latch, Uif::wr_camcr);
        0x28 UIFCAMRDR  L1 off r(Uif::rd_camrdr);
        0x2A UIFUISTR   L1 off rw(Uif::rd_uistr, Uif::wr_uistr);
        0x2C UIFUICR    L1 off rw(Uif::rd_latch, Uif::wr_uicr);
        0x2E UIFUISER   L0 off rw(Uif::rd_latch, Uif::wr_latch);
        0x32 UIFLCD2CR  L1 off rw(Uif::rd_latch, Uif::wr_lcd2cr);
        0x34 UIFLCD2TDR L1 off rw(Uif::rd_latch, Uif::wr_lcd2tdr);
        0x36 UIFCTDB    L0 off rw(Uif::rd_latch, Uif::wr_latch);
        0x38 UIFCRDB    L0 off rw(Uif::rd_latch, Uif::wr_latch);
        0x3A UIFCRCR    L0 off rw(Uif::rd_latch, Uif::wr_latch);
        0x3C UIFCSER    L0 off rw(Uif::rd_latch, Uif::wr_latch);
        0x3E UIFCSTR    L0 off rw(Uif::rd_latch, Uif::wr_latch);
    }
}

impl Device for Uif {
    // Its known-limitations row is `ngfxe-ip-upp::uif`.
    const FIDELITY: Fidelity = Fidelity {
        device: "uif",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// A read with no panel and no camera fitted.
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.read_with(a, fx, &mut UifPorts::none())
    }

    /// A write with no panel and no camera fitted.
    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.write_with(a, value, fx, &mut UifPorts::none());
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(self.peek_with::<NoPanel>(off, None))
    }

    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        self.reset_with(cx);
    }
}
