// SPDX-License-Identifier: MPL-2.0

//! ACCIF, the accessory interface block at `0x06010500`: the FBUS UART ("F"), the IrDA SIR data path and, on a board
//! that wires it to another node, the third port ("L", [`wired`]); every other function of the block (fast IrDA, the
//! third port elsewhere, "NTI", the M* words) is storage.
//!
//! The block has no register table. Every cell is storage, seven offsets are set/clear pairs (a write of 1s sets them
//! in its cell and clears them in its partner) \[S; R: ESIM's model\], and eight registers act, so no access counts as
//! unknown, read-only or reserved.
//!
//! The F-UART [C; R: ESIM]: a write to ACCIFFTXR (+0x00) sends the high byte, then the low byte unless FSSR bit 1
//! (8-bit TX) is set, one byte-time each at the programmed divisor (FBRSR: bits 11..0 integer, 15..13 eighths, over 16×
//! oversampling; the UART clock is the machine clock \[S\]). FSSR bit 8 is 0 while they leave; then the TX net fires. A
//! message arriving raises the wake once. Each byte lands in ACCIFFRXR's high byte with the RX net, the next only once
//! FRXR has been read and a byte-time after the previous one. A byte left unread for 10 ms is overrun by the next and
//! the arrival is signalled again. This tolerance is the model's \[D\]: without it a PC talking to a booting phone
//! leaves the cable dead. With the ring routed to it (RBCSR bits 2..1 = 3) the F-UART moves its bytes through RBTXR and
//! RBRXR instead, and infrared has no ring (`accif/ring.rs`).
//!
//! The IR handshake \[C\]: IRUSR bit 6 follows IRCSR bit 10 at once (the firmware spins on it with no timeout).
//!
//! The IrDA data path [C use, D model]: the firmware does all SIR framing in software, and the silicon moves bytes
//! through the accessory ring buffer, 16 words each way, fed by BRAIN DMA channel 1. TX words leave at the IRBRSR
//! byte-time. Once a CPU write has armed it (a TX flush disarms), the TX DMA request is asserted while fewer than two
//! words are queued. With IRCSR bit 1 (8-bit TX), the CPU supplies its byte in the high half and BRAIN DMA supplies
//! its byte in the low half \[C:run: IrLAP discovery reply on the early UPP8M\]. RX bytes from the far end are packed into
//! words (the first in the high half, or one a word with IRCSR bit 0), and the RX request is asserted while a word
//! waits. A received IRFER byte (0xC1) completes a half-filled word or, alone, never reaches the ring. The IR RX net
//! fires per RX entry, and the frame end's once the ring has drained. Nothing leaves or arrives unless SIR is on,
//! the ring is routed to IR and the transceiver is powered (the board's SD line, [`Accif::ir_power`]). With IRCSR
//! bit 3 clear the receiver hears the phone's own LED.
//!
//! A driver that serves the ring from interrupts instead, a byte a word and no DMA, uses more of the block \[C:fw: the
//! NHL-10's `euart1.pdd`, 5.53.0\]: a net of its own for the TX ring (`0x13`) and one for anything heard (`0x12`), the RX
//! net at the words RBRXICWR asks for (0 and 1: every one), the frame end's as its byte arrives, whatever the ring holds,
//! and IRUSR bit 2 while nothing is left to send. [`Accif::serve_ir`] turns that on; a node that doesn't call it keeps
//! the behaviour above.
//!
//! Every interrupt is raised from [`Accif::tick`], outside any register callback, on the nets the node wires
//! ([`AccifNets`]). The host sides ([`Accif::host_send`] and kin) are the world outside the phone (the FBUS cable's PC,
//! the far IrDA device); their FIFOs, 8 KiB each, are saved whole.
//!
//! # The DSP's side (LLE mode)
//!
//! The DSP drives the F-UART too \[D\]: its reached code reads and writes the [`F_REGS`] (ports `0x8280`–`0x8284`,
//! `0x829E`; 04.08) \[C\], none on the way to `main`'s first idle. One UART serves both masters, so in LLE mode
//! ([`Accif::with_lle`]) the DSP's accesses take the same dispatch. The DSP side only reports: each F-UART register's
//! reads and writes by side, who started each TX word, and concurrent use, a TX word started while the other side's was
//! still on the wire \[S: the two processors arbitrate shared RHEA peripherals by the API RAM's `RHEA_PERIF`
//! semaphores; a crossing is what an unheld semaphore would let happen\]. The semaphores are not modelled.
//! `tests/hle_pins.rs` pins HLE mode's behaviour; the DSP side's state is [`LLE_SECTION`], LLE mode only.

mod clock;
mod fuart;
mod host;
mod ir;
pub mod lport;
pub mod lvoice;
mod ring;
pub mod wired;

use alloc::boxed::Box;

use ngfxe_emu_bus::{Device, Fidelity, Rung, Side};
use ngfxe_emu_core::lle::LlePart;
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, NetId, ResetKind, ResultCode, Width};
use ngfxe_emu_state::{Visit, Visitor};

use crate::lle::SideCounts;

/// The block's base \[C\].
pub const BASE: u32 = 0x0601_0500;
/// The block's window \[C\] (the access-control table at `0x016CC318`).
pub const SPAN: u32 = 0x8E;
/// Halfword cells.
pub const NREGS: usize = (SPAN >> 1) as usize;

/// ACCIFFTXR.
pub const FTXR: u32 = 0x00;
/// ACCIFFRXR.
pub const FRXR: u32 = 0x02;
/// ACCIFFSSR (a pair with FSCR).
pub const FSSR: u32 = 0x04;
/// ACCIFFSCR.
pub const FSCR: u32 = 0x06;
/// ACCIFFBRSR: the F-UART's divisor.
pub const FBRSR: u32 = 0x08;
/// FSSR bit 0: one byte per FRXR word.
pub const FS_RX8: u16 = 0x0001;
/// FSSR bit 1: one byte per FTXR write.
pub const FS_TX8: u16 = 0x0002;
/// FSSR bit 7: nothing waits to be sent (moves with the ring alone).
pub const FS_TXNONE: u16 = 0x0080;
/// FSSR bit 8: TX empty.
pub const FS_TXEMPTY: u16 = 0x0100;

/// ACCIFIRCSR (a pair with IRCCR).
pub const IRCSR: u32 = 0x10;
/// ACCIFIRCCR.
pub const IRCCR: u32 = 0x12;
/// ACCIFIRUSR: IR status.
pub const IRUSR: u32 = 0x14;
/// IRCSR bit 10: the handshake's request.
pub const IR_REQ: u16 = 0x0400;
/// IRUSR bit 6: its answer.
pub const IRUS_ACK: u16 = 0x0040;
/// IRUSR bit 2: nothing is left to send ([`Accif::serve_ir`]).
pub const IRUS_TXEMPTY: u16 = 0x0004;
/// ACCIFIRBRSR: the IrDA divisor.
pub const IRBRSR: u32 = 0x18;
/// IRTXPR.
pub const IRTXPR: u32 = 0x2C;
/// ACCIFCSR (a pair with CCR).
pub const CSR: u32 = 0x3A;
/// ACCIFCCR.
pub const CCR: u32 = 0x3C;
/// IRFER: the byte that ends a frame.
pub const IRFER: u32 = 0x4A;
/// RBTXR: the ring's TX data register.
pub const RBTXR: u32 = 0x54;
/// RBRXR: the ring's RX data register.
pub const RBRXR: u32 = 0x56;
/// RBTXICWR: the words the TX net waits for (storage: the net fires as the ring runs empty).
pub const RBTXICWR: u32 = 0x5A;
/// RBTXCR: TX pointers.
pub const RBTXCR: u32 = 0x5C;
/// RBRXICWR: the words waiting that fire the RX net.
pub const RBRXICWR: u32 = 0x60;
/// RBRXCR: RX pointers.
pub const RBRXCR: u32 = 0x62;
/// RBCSR (a pair with RBCCR).
pub const RBCSR: u32 = 0x6A;
/// RBCCR.
pub const RBCCR: u32 = 0x6C;
/// IRCSR bit 0: a byte per RX word.
pub const IR_RX8: u16 = 0x0001;
/// IRCSR bit 1: a byte per TX word.
pub const IR_TX8: u16 = 0x0002;
/// IRCSR bit 3: deaf to its own LED. Switching infrared on sets it; only the driver's tests of the transceiver clear it,
/// to count what they send themselves \[C:fw: RH-12's 05.50 at `0x9E604` and `0x9E714`\].
pub const IR_NOECHO: u16 = 0x0008;
/// IRCSR bit 9: every driver sets it as it switches infrared on, and none clears it \[C:fw: RH-12's 05.50 at `0x9E60E`,
/// RH-20's 06.34 at `0x113F06`, NHM-7's 06.20 at `0x2B1E14`, the NHL-10's `euart1.pdd`\] ([`Accif::ir_hears`]).
pub const IR_RXON: u16 = 0x0200;
/// ACCIFCSR bit 1: SIR off.
pub const CS_SIROFF: u16 = 0x0002;
/// RBCSR bits 2..1: the ring's route; 0 = IR, 2 = none, 3 = the F-UART.
pub const RB_ROUTE: u16 = 0x0006;
/// The route to the F-UART.
pub const RB_FUART: u16 = 0x0006;
/// RBCSR bit 3: flush TX (a pulse).
pub const RB_TXFLUSH: u16 = 0x0008;
/// RBCSR bit 4: flush RX.
pub const RB_RXFLUSH: u16 = 0x0010;
/// The ring's words, each way \[D\].
pub const RB_WORDS: usize = 16;
/// Words the TX DMA may run ahead: the one on the wire and the one in the holding register.
pub const IR_TX_DEPTH: u32 = 2;

/// The block's output nets, wired by the node (`ngfxe_node_upp::wiring::ACCIF`); the FIQ ids are the UPP8M's \[C\].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct AccifNets {
    /// RX activity, the wake-up (`HW_AccFBusActivityInt`, FIQ `0x15`).
    pub wake: NetId,
    /// A TX word sent (`HW_AccFBusTxInt`, FIQ `0x16`).
    pub tx: NetId,
    /// An RX byte in FRXR (`HW_AccFBusRxInt`, FIQ `0x17`).
    pub rx: NetId,
    /// An IrDA frame's end, the ring drained (`HW_AccFIRFrameEndInt`, FIQ `0x0F`).
    pub ir_frame_end: NetId,
    /// An IrDA RX ring entry (`HW_AccIRRxInt1`, FIQ `0x14`).
    pub ir_rx: NetId,
}

/// The nets of an infrared ring that the firmware serves from interrupts ([`Accif::serve_ir`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct IrServed {
    /// The TX ring has run empty (FIQ `0x13`).
    pub tx: NetId,
    /// Something is heard (FIQ `0x12`).
    pub heard: NetId,
}

/// Each host-side FIFO's bytes: a whole FBUS frame is 6 + 1024 + 5 bytes at most, and a preamble.
pub const FIFO: usize = 8192;
/// A received byte unread for 1/100 s is overrun by the next.
pub const RX_STALE_DIV: u64 = 100;

/// The `accif` section's version.
pub const STATE_VERSION: u32 = 3;

/// The block's set/clear pairs \[S; R: ESIM's model\].
const PAIRS: [(u32, u32); 7] = [
    (0x04, 0x06),
    (0x10, 0x12),
    (0x36, 0x38),
    (0x3A, 0x3C),
    (0x6A, 0x6C),
    (0x72, 0x74),
    (0x8A, 0x8C),
];

/// A host-side FIFO: saved whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccifFifo {
    /// The ring.
    pub b: Box<[u8; FIFO]>,
    /// The oldest byte.
    pub head: u32,
    /// Where the next goes.
    pub tail: u32,
    /// Bytes queued.
    pub n: u32,
}

impl Default for AccifFifo {
    fn default() -> Self {
        AccifFifo {
            b: Box::new([0; FIFO]),
            head: 0,
            tail: 0,
            n: 0,
        }
    }
}

impl AccifFifo {
    /// Queues a byte: false when full.
    pub fn put(&mut self, b: u8) -> bool {
        if self.n as usize == FIFO {
            return false;
        }
        self.b[self.tail as usize % FIFO] = b;
        self.tail = (self.tail + 1) % FIFO as u32;
        self.n += 1;
        true
    }

    /// The oldest byte, or `None` when the FIFO is empty.
    pub fn get(&mut self) -> Option<u8> {
        if self.n == 0 {
            return None;
        }
        let b = self.b[self.head as usize % FIFO];
        self.head = (self.head + 1) % FIFO as u32;
        self.n -= 1;
        Some(b)
    }

    /// The oldest bytes into `out`, as many as it holds and the FIFO has: how many.
    pub fn drain_into(&mut self, out: &mut [u8]) -> usize {
        let mut k = 0;
        while k < out.len() {
            match self.get() {
                Some(b) => out[k] = b,
                None => break,
            }
            k += 1;
        }
        k
    }
}

/// The bytes whole, the indices, and a refusal of an index out of range.
impl Visit for AccifFifo {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("f->b");
        v.bytes(&mut self.b[..]);
        v.field("f->head");
        v.u32(&mut self.head);
        v.field("f->tail");
        v.u32(&mut self.tail);
        v.field("f->n");
        v.u32(&mut self.n);
        if v.loading() && v.ok() && (self.head as usize >= FIFO || self.tail as usize >= FIFO || self.n as usize > FIFO)
        {
            v.fail(ResultCode::ErrFormat, "a FIFO index is out of range".into());
        }
    }
}

/// The IrDA side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccifIr {
    /// The transceiver's SD line: on.
    pub powered: bool,
    /// TX bytes queued, in order ...
    pub tx_b: [u8; 2 * RB_WORDS],
    /// ... each the last of its word or not.
    pub tx_eow: [bool; 2 * RB_WORDS],
    /// The oldest queued byte.
    pub tx_head: u32,
    /// Bytes queued.
    pub tx_n: u32,
    /// Words queued, not yet all out.
    pub tx_words: u32,
    /// When the head byte has left the LED.
    pub tx_next_at: u64,
    /// A CPU write since the last TX flush.
    pub tx_armed: bool,
    /// RBTXCR's write pointer.
    pub tx_wp: u32,
    /// RBTXCR's read pointer.
    pub tx_rp: u32,
    /// The phone's bytes, for the far end.
    pub to_host: AccifFifo,
    /// The far end's bytes, in the air.
    pub from_host: AccifFifo,
    /// The next byte may land from here.
    pub rx_next_at: u64,
    /// The RX ring.
    pub rx_w: [u16; RB_WORDS],
    /// Its oldest word.
    pub rx_head: u32,
    /// Words in it.
    pub rx_n: u32,
    /// A word being filled ...
    pub rx_part: u16,
    /// ... with its high byte.
    pub rx_half: bool,
    /// An IRFER byte, waiting for the drain.
    pub rx_frame_end: bool,
    /// RBRXCR's write pointer.
    pub rx_wp: u32,
    /// RBRXCR's read pointer.
    pub rx_rp: u32,
    /// Counters.
    pub n_tx_bytes: u64,
    /// ...
    pub n_tx_dropped: u64,
    /// ...
    pub n_rx_bytes: u64,
    /// ...
    pub n_rx_dropped: u64,
    /// ...
    pub n_rx_overflow: u64,
    /// ...
    pub n_rx_frames: u64,
    /// ...
    pub n_echo: u64,
    /// ...
    pub n_flushes: u64,
}

impl Default for AccifIr {
    fn default() -> Self {
        AccifIr {
            powered: false,
            tx_b: [0; 2 * RB_WORDS],
            tx_eow: [false; 2 * RB_WORDS],
            tx_head: 0,
            tx_n: 0,
            tx_words: 0,
            tx_next_at: 0,
            tx_armed: false,
            tx_wp: 0,
            tx_rp: 0,
            to_host: AccifFifo::default(),
            from_host: AccifFifo::default(),
            rx_next_at: 0,
            rx_w: [0; RB_WORDS],
            rx_head: 0,
            rx_n: 0,
            rx_part: 0,
            rx_half: false,
            rx_frame_end: false,
            rx_wp: 0,
            rx_rp: 0,
            n_tx_bytes: 0,
            n_tx_dropped: 0,
            n_rx_bytes: 0,
            n_rx_dropped: 0,
            n_rx_overflow: 0,
            n_rx_frames: 0,
            n_echo: 0,
            n_flushes: 0,
        }
    }
}

/// Field by field, and a range check at the end.
impl Visit for AccifIr {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("r->powered");
        v.bool(&mut self.powered);
        v.field("r->tx_b");
        v.bytes(&mut self.tx_b);
        v.field("r->tx_eow");
        self.tx_eow.visit(v);
        v.field("r->tx_head");
        v.u32(&mut self.tx_head);
        v.field("r->tx_n");
        v.u32(&mut self.tx_n);
        v.field("r->tx_words");
        v.u32(&mut self.tx_words);
        v.field("r->tx_next_at");
        v.u64(&mut self.tx_next_at);
        v.field("r->tx_armed");
        v.bool(&mut self.tx_armed);
        v.field("r->tx_wp");
        v.u32(&mut self.tx_wp);
        v.field("r->tx_rp");
        v.u32(&mut self.tx_rp);
        self.to_host.visit(v);
        self.from_host.visit(v);
        v.field("r->rx_next_at");
        v.u64(&mut self.rx_next_at);
        v.field("r->rx_w");
        self.rx_w.visit(v);
        v.field("r->rx_head");
        v.u32(&mut self.rx_head);
        v.field("r->rx_n");
        v.u32(&mut self.rx_n);
        v.field("r->rx_part");
        v.u16(&mut self.rx_part);
        v.field("r->rx_half");
        v.bool(&mut self.rx_half);
        v.field("r->rx_frame_end");
        v.bool(&mut self.rx_frame_end);
        v.field("r->rx_wp");
        v.u32(&mut self.rx_wp);
        v.field("r->rx_rp");
        v.u32(&mut self.rx_rp);
        v.field("r->n_tx_bytes");
        v.u64(&mut self.n_tx_bytes);
        v.field("r->n_tx_dropped");
        v.u64(&mut self.n_tx_dropped);
        v.field("r->n_rx_bytes");
        v.u64(&mut self.n_rx_bytes);
        v.field("r->n_rx_dropped");
        v.u64(&mut self.n_rx_dropped);
        v.field("r->n_rx_overflow");
        v.u64(&mut self.n_rx_overflow);
        v.field("r->n_rx_frames");
        v.u64(&mut self.n_rx_frames);
        v.field("r->n_echo");
        v.u64(&mut self.n_echo);
        v.field("r->n_flushes");
        v.u64(&mut self.n_flushes);
        let words = RB_WORDS as u32;
        if v.loading()
            && v.ok()
            && (self.tx_head >= 2 * words
                || self.tx_n > 2 * words
                || self.tx_words > words
                || self.rx_head >= words
                || self.rx_n > words
                || self.tx_wp > 0x0F
                || self.tx_rp > 0x0F
                || self.rx_wp > 0x0F
                || self.rx_rp > 0x0F)
        {
            v.fail(ResultCode::ErrFormat, "an IrDA ring index is out of range".into());
        }
    }
}

/// How the node builds the block (`ngfxe_node_upp::wiring::accif` on the UPP8M).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AccifConfig {
    /// The machine clock (26 MHz on every registered UPP board).
    pub machine_hz: u64,
    /// The divisor's input clock \[S\]: the machine clock on the UPP8M.
    pub uart_hz: u32,
    /// What its interrupts drive.
    pub nets: AccifNets,
}

/// ACCIF.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "a->")]
pub struct Accif {
    /// Every register's cell.
    #[state]
    pub reg: [u16; NREGS],
    /// The machine clock.
    #[fact("the machine clock")]
    pub machine_hz: u64,
    /// The UART clock \[S\].
    #[fact("the UART clock")]
    pub uart_hz: u32,
    /// A word is on the TX wire.
    #[state]
    pub tx_busy: bool,
    /// Its bytes (and any written while busy).
    #[whole]
    pub tx_word: [u8; 4],
    /// How many.
    #[state]
    pub tx_n: u32,
    /// When they have left.
    #[state]
    pub tx_done_at: u64,
    /// The phone's bytes, for the host.
    #[state]
    pub to_host: AccifFifo,
    /// The host's bytes, for the phone.
    #[state]
    pub from_host: AccifFifo,
    /// A message is arriving (the wake raised).
    #[state]
    pub rx_burst: bool,
    /// FRXR loaded and not yet read.
    #[state]
    pub frx_full: bool,
    /// When it was loaded.
    #[state]
    pub frx_loaded_at: u64,
    /// The next RX byte may land from here.
    #[state]
    pub rx_next_at: u64,
    /// FTXR writes.
    #[state]
    pub n_tx_writes: u64,
    /// Bytes sent.
    #[state]
    pub n_tx_bytes: u64,
    /// FTXR writes while busy.
    #[state]
    pub n_tx_overlap: u64,
    /// Bytes the host FIFO dropped (full: the oldest goes).
    #[state]
    pub n_host_drop: u64,
    /// Bytes received.
    #[state]
    pub n_rx_bytes: u64,
    /// FRXR reads.
    #[state]
    pub n_rx_reads: u64,
    /// Wake-ups raised.
    #[state]
    pub n_wakes: u64,
    /// Bytes overrun unread.
    #[state]
    pub n_rx_overruns: u64,
    /// IRUSR reads (0 unless IR was opened).
    #[state]
    pub n_ir_status_reads: u64,
    /// The IrDA side.
    #[state]
    pub ir: AccifIr,
    /// What its interrupts drive (the node's wiring).
    #[skip(wiring)]
    nets: AccifNets,
    /// The infrared ring's further nets, where the firmware serves it from interrupts ([`Accif::serve_ir`]).
    #[skip(wiring)]
    ir_served: Option<IrServed>,
    /// The DSP's side (`None` in HLE mode); its state is the [`LLE_SECTION`] section.
    #[skip(wiring)]
    pub lle: Option<LlePart<AccifLle>>,
    /// Nothing is fitted on the third port's rings, so nothing ever waits to be sent on it: `LSSR` reads [`LS_TXNONE`]
    /// and [`LS_LINE_EMPTY`] set ([`Accif::set_lport_idle`]). Wiring, never state.
    #[skip(wiring)]
    lport_idle: bool,
    /// The third port's rings and transmitter, on a board that wires it to another node ([`Accif::wire_lport`]); their
    /// state is the [`wired::SECTION`] section.
    #[skip(wiring)]
    pub wired: Option<Box<wired::Wired>>,
}

/// The block's section leaf (`upp.accif` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("accif", STATE_VERSION);
/// The DSP side's section (LLE mode only): the block's `lle` sub-section.
pub const LLE_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("accif", "lle", crate::lle::LLE_STATE_VERSION);

/// The F-UART registers the DSP reaches, in the report's order.
pub const F_REGS: [(u32, &str); 6] = [
    (FTXR, "ACCIFFTXR"),
    (FRXR, "ACCIFFRXR"),
    (FSSR, "ACCIFFSSR"),
    (FSCR, "ACCIFFSCR"),
    (FBRSR, "ACCIFFBRSR"),
    (CCR, "ACCIFCCR"),
];

/// ACCIF's DSP side in LLE mode: what it reports.
#[derive(Clone, PartialEq, Eq, Debug, Hash, ngfxe_emu_state::Visit)]
pub struct AccifLle {
    /// The DSP agent's bus master (wiring: the node's master table).
    #[skip(wiring)]
    pub dsp: MasterId,
    /// Each of [`F_REGS`]' reads and writes by side.
    #[state]
    pub f: [SideCounts; 6],
    /// Every other offset's reads and writes by side.
    #[state]
    pub other: SideCounts,
    /// TX words started, by side.
    #[state]
    pub tx_by: [u64; 2],
    /// The DSP started the word on the wire (or the last one).
    #[state]
    pub tx_dsp: bool,
    /// TX words started while the other side's word was on the wire: concurrent use.
    #[state]
    pub tx_crossed: u64,
}

impl AccifLle {
    /// The DSP side, untouched.
    #[must_use]
    pub const fn new(dsp: MasterId) -> AccifLle {
        AccifLle {
            dsp,
            f: [[0; 4]; 6],
            other: [0; 4],
            tx_by: [0; 2],
            tx_dsp: false,
            tx_crossed: 0,
        }
    }

    /// Counts an access; for a TX word, who started it and whether it crossed the other side's.
    fn count(&mut self, a: &Access, busy: bool) {
        let side = Side::of(a, self.dsp);
        let k = side.index() + if a.is_write() { 2 } else { 0 };
        match F_REGS.iter().position(|&(o, _)| o == a.off) {
            Some(i) => self.f[i][k] += 1,
            None => self.other[k] += 1,
        }
        if a.is_write() && a.off == FTXR {
            let dsp = side == Side::Dsp;
            if busy && dsp != self.tx_dsp {
                self.tx_crossed += 1;
            }
            self.tx_by[side.index()] += 1;
            self.tx_dsp = dsp;
        }
    }
}

impl Accif {
    /// The block after its power-on reset, the transceiver on until a board line says otherwise.
    #[must_use]
    pub fn new(cfg: &AccifConfig) -> Accif {
        let mut a = Accif {
            reg: [0; NREGS],
            machine_hz: cfg.machine_hz,
            uart_hz: cfg.uart_hz,
            tx_busy: false,
            tx_word: [0; 4],
            tx_n: 0,
            tx_done_at: 0,
            to_host: AccifFifo::default(),
            from_host: AccifFifo::default(),
            rx_burst: false,
            frx_full: false,
            frx_loaded_at: 0,
            rx_next_at: 0,
            n_tx_writes: 0,
            n_tx_bytes: 0,
            n_tx_overlap: 0,
            n_host_drop: 0,
            n_rx_bytes: 0,
            n_rx_reads: 0,
            n_wakes: 0,
            n_rx_overruns: 0,
            n_ir_status_reads: 0,
            ir: AccifIr {
                powered: true,
                ..AccifIr::default()
            },
            nets: cfg.nets,
            ir_served: None,
            lle: None,
            lport_idle: false,
            wired: None,
        };
        a.reset_state();
        a
    }

    /// The block for LLE mode: [`Accif::new`]'s, with a DSP side for the DSP agent at bus master `dsp`.
    #[must_use]
    pub fn with_lle(cfg: &AccifConfig, dsp: MasterId) -> Accif {
        let mut a = Accif::new(cfg);
        a.lle = ngfxe_emu_core::lle::part(AccifLle::new(dsp));
        a
    }

    /// Declares the third port empty: no chip on its rings, so nothing waits to be sent or is on the line, and `LSSR`
    /// reads [`LS_TXNONE`] and [`LS_LINE_EMPTY`] set; the port's bytes go nowhere. The node calls it before the first step
    /// on a board with no part on the rings. The block keeps the bits as written unless told: no section changes.
    pub const fn set_lport_idle(&mut self, on: bool) {
        self.lport_idle = on;
    }

    /// Declares the infrared ring served from interrupts, on `nets` (the module's text has what changes). The node calls it
    /// before the first step on a die whose firmware does so. Wiring: no section changes.
    pub const fn serve_ir(&mut self, nets: IrServed) {
        self.ir_served = Some(nets);
    }

    /// `LSSR` as read: its cell, with [`LS_TXNONE`] and [`LS_LINE_EMPTY`] set where the third port is empty, and the
    /// port's status where a board wires it.
    #[must_use]
    pub const fn lssr(&self) -> u16 {
        let v = self.reg[(LSSR >> 1) as usize];
        match &self.wired {
            Some(p) => Self::l_status(v, p),
            None if self.lport_idle => v | LS_TXNONE | LS_LINE_EMPTY,
            None => v,
        }
    }

    /// The DSP side's report line (LLE mode); nothing in HLE mode.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report_lle(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let Some(l) = self.lle.as_deref() else {
            return Ok(());
        };
        write!(f, "accif.dsp  F-UART by side (dsp r/w, mcu r/w):")?;
        for (i, (_, name)) in F_REGS.iter().enumerate() {
            let c = l.f[i];
            write!(f, " {name} {}/{} {}/{}", c[1], c[3], c[0], c[2])?;
        }
        writeln!(
            f,
            "; TX words started by the dsp {}, the mcu {}; crossed (concurrent use) {}",
            l.tx_by[1], l.tx_by[0], l.tx_crossed
        )
    }

    const fn cell_index(off: u32) -> usize {
        (off >> 1) as usize % NREGS
    }

    const fn fssr(&self) -> u16 {
        self.reg[(FSSR >> 1) as usize]
    }

    /// IRUSR: bit 6 answers IRCSR bit 10, and bit 2 says an interrupt-served ring has nothing left to send; everything
    /// else is storage.
    #[must_use]
    pub const fn irusr(&self) -> u16 {
        let req = self.reg[(IRCSR >> 1) as usize] & IR_REQ;
        let kept = self.reg[(IRUSR >> 1) as usize] & (0xFFFF ^ IRUS_ACK);
        let sent = self.ir_served.is_some() && self.ir.tx_n == 0;
        kept | if req != 0 { IRUS_ACK } else { 0 } | if sent { IRUS_TXEMPTY } else { 0 }
    }

    /// The UART sets or clears its status `bits` in FSSR and the opposite in FSCR.
    const fn fs_status(&mut self, bits: u16, set: bool) {
        let (s, c) = ((FSSR >> 1) as usize, (FSCR >> 1) as usize);
        if set {
            self.reg[s] |= bits;
            self.reg[c] &= !bits;
        } else {
            self.reg[c] |= bits;
            self.reg[s] &= !bits;
        }
    }

    /// One byte (start + 8 + stop) at a divisor in FBRSR's format, in machine ticks.
    const fn byte_ticks_at(&self, br: u16, dflt: u16) -> u64 {
        let mut div8 = (br & 0x0FFF) as u64 * 8 + ((br >> 13) & 7) as u64;
        if div8 == 0 {
            div8 = (dflt & 0x0FFF) as u64 * 8 + ((dflt >> 13) & 7) as u64;
        }
        let uart_cycles = 10 * 16 * div8 / 8;
        let t = if self.uart_hz != 0 {
            uart_cycles * self.machine_hz / self.uart_hz as u64
        } else {
            uart_cycles
        };
        if t != 0 { t } else { 1 }
    }

    /// Machine ticks one F-UART byte takes at the programmed rate.
    #[must_use]
    pub const fn byte_ticks(&self) -> u64 {
        self.byte_ticks_at(self.reg[(FBRSR >> 1) as usize], 0x200E)
    }

    /// Machine ticks one SIR byte takes at the IRBRSR rate (9,600 bit/s at ESIM's reset value).
    #[must_use]
    pub const fn ir_byte_ticks(&self) -> u64 {
        self.byte_ticks_at(self.reg[(IRBRSR >> 1) as usize], 0x40A9)
    }

    /// Machine ticks one byte of TIKU's third port takes at the LBRSR rate, read as FBRSR is \[C:fw: 05.50's rates for
    /// the port, `0x54AB20`: 0x4001 for 1.3 Mbit/s, 0xC001 for 921.6 kbit/s, 0x8003 for 460.8 kbit/s\]; 0x0014, the
    /// value its driver writes first, while LBRSR reads 0 \[S\]. The block itself does nothing with the port: its node
    /// does.
    #[must_use]
    pub const fn l_byte_ticks(&self) -> u64 {
        self.byte_ticks_at(self.reg[(LBRSR >> 1) as usize], 0x0014)
    }
}

impl Device for Accif {
    // Its known-limitations row: `ngfxe-ip-upp::ACCIF`.
    const FIDELITY: Fidelity = Fidelity {
        device: "ACCIF",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// A special register's hook, else the cell; 0 past the block. In LLE mode the access is counted by side first.
    fn read(&mut self, a: &Access, _: &mut Effects) -> u32 {
        if let Some(l) = self.lle.as_deref_mut() {
            l.count(a, self.tx_busy);
        }
        if a.off >= SPAN {
            return 0;
        }
        match self.special_read(a.off) {
            Some(v) => v,
            None => u32::from(self.reg[Self::cell_index(a.off)]),
        }
    }

    /// FRXR and RBRXR refuse writes; a pair's cell sets and its partner clears; any other cell stores; then a special
    /// register's hook.
    fn write(&mut self, a: &Access, value: u32, _: &mut Effects) {
        if let Some(l) = self.lle.as_deref_mut() {
            l.count(a, self.tx_busy);
        }
        let off = a.off;
        if off >= SPAN || off == FRXR || off == RBRXR {
            return;
        }
        let v16 = value as u16;
        let fuart = self.ring_fuart();
        let mut paired = false;
        for &(x, y) in &PAIRS {
            if off == x || off == y {
                let other = if off == x { y } else { x };
                self.reg[Self::cell_index(off)] |= v16;
                self.reg[Self::cell_index(other)] &= !v16;
                paired = true;
                break;
            }
        }
        if !paired {
            self.reg[Self::cell_index(off)] = v16;
        }
        let now = crate::clock::ticks(a.time);
        match off {
            FTXR => self.tx_start(now, v16),
            RBTXR if fuart => self.ring_tx_word(now, v16),
            RBTXR => self.ir_tx_word(now, v16, a.is_dma()),
            RBCSR => self.ir_flush(v16),
            LRBTXR | LRBCSR => self.l_write(off, v16, a.is_dma()),
            _ => {}
        }
        if fuart && !self.ring_fuart() {
            self.ring_unroute();
        }
    }

    /// The hooks' values without their side effects.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(match off {
            IRUSR => u32::from(self.irusr()),
            RBRXR => {
                if self.ir.rx_n != 0 {
                    u32::from(self.ir.rx_w[self.ir.rx_head as usize % RB_WORDS])
                } else {
                    0
                }
            }
            RBRXCR => (self.ir.rx_wp << 4) | self.ir.rx_rp,
            RBTXCR => (self.ir.tx_wp << 4) | self.ir.tx_rp,
            LSSR => u32::from(self.lssr()),
            _ if off < SPAN => match self.l_peek(off) {
                Some(v) => v,
                None => u32::from(self.reg[(off >> 1) as usize]),
            },
            _ => 0,
        })
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}

// The fast infrared block and the third port ("L"), named as in Nokia's register tool (TIKU's "TikuEdge v1.1", the
// UPP's offsets): storage only, but for the port where a board wires it to another node ([`wired`]). The third port's
// rings are [`lport`]'s, beside the block where a node has a chip on them; TIKU's firmware drives the block for the
// 6230's 1.152 Mbit/s infrared and its Bluetooth chip's port, whose rings TIKU's node models (`ngfxe-node-tiku`'s
// `bluetooth`).

/// ACCIFFIRRXR: fast infrared's received word (read-only in the tool).
pub const FIRRXR: u32 = 0x2E;
/// ACCIFFIRSVR.
pub const FIRSVR: u32 = 0x30;
/// ACCIFFIRTXWR.
pub const FIRTXWR: u32 = 0x32;
/// ACCIFFIRTXFR.
pub const FIRTXFR: u32 = 0x34;
/// ACCIFFIRSSR (a pair with FIRSCR).
pub const FIRSSR: u32 = 0x36;
/// ACCIFFIRSCR.
pub const FIRSCR: u32 = 0x38;
/// ACCIFFIRTXMCR.
pub const FIRTXMCR: u32 = 0x4C;
/// ACCIFFIRTXPR.
pub const FIRTXPR: u32 = 0x4E;
/// ACCIFFIRSR: fast infrared's status (read-only in the tool).
pub const FIRSR: u32 = 0x50;
/// ACCIFFIRRCCR.
pub const FIRRCCR: u32 = 0x52;
/// ACCIFFIRCWR (read-only in the tool).
pub const FIRCWR: u32 = 0x66;
/// ACCIFFIRDR (read-only in the tool).
pub const FIRDR: u32 = 0x68;
/// ACCIFLTXR: the third port's transmit word.
pub const LTXR: u32 = 0x6E;
/// ACCIFLRXR: its received word (read-only in the tool).
pub const LRXR: u32 = 0x70;
/// ACCIFLSSR (a pair with LSCR).
pub const LSSR: u32 = 0x72;
/// LSSR bit 7: nothing waits to be sent, as FSSR's bit 7 is the F-UART's \[D: the same pair's layout, the register
/// tool's names\]; read set on a block whose node fits nothing on the third port ([`Accif::set_lport_idle`]).
pub const LS_TXNONE: u16 = 0x0080;
/// LSSR bit 9: the last word has left the line \[C:fw: the 6600's DSP program waits for it before it switches the port's
/// words off (`0x845C01`)\]; read set where [`LS_TXNONE`] is.
pub const LS_LINE_EMPTY: u16 = 0x0200;
/// ACCIFLSCR.
pub const LSCR: u32 = 0x74;
/// ACCIFLBRSR: its divisor.
pub const LBRSR: u32 = 0x76;
/// ACCIFLSR: its status (read-only in the tool).
pub const LSR: u32 = 0x78;
/// ACCIFLRBTXR: its ring's TX data register.
pub const LRBTXR: u32 = 0x7A;
/// ACCIFLRBRXR: its ring's RX data register (read-only in the tool).
pub const LRBRXR: u32 = 0x7C;
/// ACCIFLRBTXDCWR.
pub const LRBTXDCWR: u32 = 0x7E;
/// ACCIFLRBTXICWR.
pub const LRBTXICWR: u32 = 0x80;
/// ACCIFLRBTXCR: its TX pointers (read-only in the tool).
pub const LRBTXCR: u32 = 0x82;
/// ACCIFLRBRXDCWR.
pub const LRBRXDCWR: u32 = 0x84;
/// ACCIFLRBRXICWR.
pub const LRBRXICWR: u32 = 0x86;
/// ACCIFLRBRXCR: its RX pointers (read-only in the tool).
pub const LRBRXCR: u32 = 0x88;
/// ACCIFLRBCSR (a pair with LRBCCR; the tool marks both read-only).
pub const LRBCSR: u32 = 0x8A;
/// ACCIFLRBCCR.
pub const LRBCCR: u32 = 0x8C;
